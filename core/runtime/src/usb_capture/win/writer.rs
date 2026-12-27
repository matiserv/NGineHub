//! USBPcapCMD w prywatnym zadaniu (job) i potok, którym oddaje nagranie.
//!
//! USBPcapCMD startuje bez uprawnień i sam prosi o nie dla swojej drugiej
//! kopii. Druga kopia dziedziczy zadanie, a w zadaniu z `KILL_ON_JOB_CLOSE`
//! program nie zakłada własnego (`start_capture` w `cmd.c`). Dzięki temu
//! możemy zakończyć także proces z uprawnieniami, a po awarii NGineHub zrobi
//! to system. Samo zamknięcie potoku nie wystarcza: kopia otwiera go tylko do
//! zapisu, więc zauważy to dopiero przy następnym pakiecie.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_OPERATION_ABORTED,
    ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, LocalFree, WIN32_ERROR,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_INBOUND, ReadFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject,
    SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateEventW, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetProcessId, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcess, PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_INFORMATION,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForMultipleObjects,
    WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use super::super::{Finish, Got, Moment, Writer};
use super::describe::Introduction;
use crate::trace;

#[cfg(test)]
mod tests;

/// Zapis dla właściciela potoku, czyli bieżącego użytkownika, oraz dla
/// administratorów. Drugi wpis jest potrzebny, gdy zgodę daje inne konto.
/// Czytać nie może nikt poza nami. Liczba to `FILE_GENERIC_WRITE` razem
/// z `FILE_READ_ATTRIBUTES`, o które CreateFile prosi zawsze.
const ACCESS: PCWSTR = w!("D:P(A;;0x120196;;;OW)(A;;0x120196;;;BA)");
const PIPE_BUFFER: u32 = 256 << 10;
/// Tyle dajemy procesom na zniknięcie, żeby sterownik był znowu wolny.
const FAREWELL: Duration = Duration::from_secs(2);

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

fn is(error: &windows::core::Error, code: WIN32_ERROR) -> bool {
    error.code() == code.to_hresult()
}

/// Losowa nazwa, której nie da się zająć wcześniej.
fn pipe_name() -> io::Result<String> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    let digits: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(r"\\.\pipe\ngine-usb-{digits}"))
}

/// Jedyny egzemplarz potoku, tylko do odbioru i tylko w tym komputerze.
fn create_pipe(name: &str) -> io::Result<OwnedHandle> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: opis zwalniamy raz, po utworzeniu potoku. Uchwyt przejmuje
    // OwnedHandle dopiero po sprawdzeniu wyniku.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            ACCESS,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let pipe = CreateNamedPipeW(
            &HSTRING::from(name),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            PIPE_BUFFER,
            0,
            Some(&attributes),
        );
        let result = if pipe.is_invalid() {
            Err(io::Error::last_os_error())
        } else {
            Ok(OwnedHandle::from_raw_handle(pipe.0))
        };
        LocalFree(Some(HLOCAL(descriptor.0)));
        result
    }
}

/// Zadanie zamyka swoje procesy razem z ostatnim uchwytem, czyli naszym.
fn create_job() -> io::Result<OwnedHandle> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: nowy, nienazwany uchwyt należy do OwnedHandle.
    unsafe {
        let handle = CreateJobObjectW(None, None)?;
        let job = OwnedHandle::from_raw_handle(handle.0);
        SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )?;
        Ok(job)
    }
}

/// Proces należy do zadania od pierwszej instrukcji. Nie dziedziczy uchwytów
/// i nie ma standardowego wejścia: USBPcapCMD czekałby na nim na klawisz, a przy
/// wejściu z `NUL` kręciłby się w pętli bez przerwy.
fn spawn(program: &Path, arguments: &str, job: &OwnedHandle) -> io::Result<OwnedHandle> {
    let folder = program.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let line = format!("\"{}\" {arguments}", program.display());
    let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let jobs = [raw(job)];
    let mut length = 0;
    // SAFETY: lista atrybutów, tablica zadań i wiersz poleceń żyją do końca
    // CreateProcessW. Uchwyty nowego procesu przejmują OwnedHandle.
    unsafe {
        // Pierwsze wywołanie zawsze się nie udaje i podaje rozmiar listy.
        let _ = InitializeProcThreadAttributeList(None, 1, None, &mut length);
        let mut memory = vec![0usize; length.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(memory.as_mut_ptr().cast());
        InitializeProcThreadAttributeList(Some(list), 1, None, &mut length)?;
        let mut startup = STARTUPINFOEXW {
            lpAttributeList: list,
            ..Default::default()
        };
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        let mut process = PROCESS_INFORMATION::default();
        let result = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
            Some(jobs.as_ptr().cast()),
            size_of_val(&jobs),
            None,
            None,
        )
        .and_then(|()| {
            CreateProcessW(
                &HSTRING::from(program),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW,
                None,
                &HSTRING::from(folder),
                &startup.StartupInfo,
                &mut process,
            )
        });
        DeleteProcThreadAttributeList(list);
        result?;
        drop(OwnedHandle::from_raw_handle(process.hThread.0));
        // Bez tego pytanie o zgodę może tylko mignąć na pasku zadań.
        let _ = AllowSetForegroundWindow(process.dwProcessId);
        Ok(OwnedHandle::from_raw_handle(process.hProcess.0))
    }
}

enum Step {
    Done(u32),
    Timeout,
    /// Proces się skończył, zanim operacja doszła do skutku.
    Gone,
}

pub(in super::super) struct Worker {
    program: PathBuf,
    pipe: OwnedHandle,
    job: OwnedHandle,
    process: OwnedHandle,
    event: OwnedHandle,
    linked: bool,
    stranger: bool,
    /// Opisy urządzenia, których USBPcap sam nie zna.
    pub(super) introduction: Option<Introduction>,
}

impl Worker {
    /// Potok powstaje przed procesem, więc nikt nie zdąży podstawić swojego.
    pub fn start(program: &Path, arguments: impl FnOnce(&str) -> String) -> io::Result<Self> {
        let name = pipe_name()?;
        let pipe = create_pipe(&name)?;
        // SAFETY: nowy uchwyt zdarzenia należy do OwnedHandle.
        let event =
            unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, true, false, None)?.0) };
        let job = create_job()?;
        let process = spawn(program, &arguments(&name), &job)?;
        Ok(Self {
            program: program.to_owned(),
            pipe,
            job,
            process,
            event,
            linked: false,
            stranger: false,
            introduction: None,
        })
    }

    /// Jedna operacja na potoku. Po upływie czasu jest cofana i dopiero wtedy
    /// wracamy, więc system nie zapisze niczego do zwolnionej pamięci.
    fn perform(
        &self,
        watched: bool,
        wait: Duration,
        begin: impl FnOnce(HANDLE, *mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> windows::core::Result<Step> {
        let pipe = raw(&self.pipe);
        let mut operation = OVERLAPPED {
            hEvent: raw(&self.event),
            ..Default::default()
        };
        let mut length = 0;
        if let Err(error) = begin(pipe, &mut operation)
            && !is(&error, ERROR_IO_PENDING)
        {
            return Err(error);
        }
        let handles = [raw(&self.event), raw(&self.process)];
        let handles = &handles[..1 + usize::from(watched)];
        let milliseconds = wait.as_millis().min(1000) as u32;
        // SAFETY: `operation` i bufor żyją do GetOverlappedResult, które czeka
        // na zakończenie albo cofnięcie operacji.
        unsafe {
            let signal = WaitForMultipleObjects(handles, false, milliseconds);
            if signal.0 != 0 {
                let _ = CancelIoEx(pipe, Some(&operation));
            }
            match GetOverlappedResult(pipe, &operation, &mut length, true) {
                // Operacja mogła się udać tuż przed cofnięciem.
                Ok(()) => Ok(Step::Done(length)),
                Err(error) if is(&error, ERROR_OPERATION_ABORTED) => match signal.0 {
                    1 => Ok(Step::Gone),
                    _ => Ok(Step::Timeout),
                },
                Err(error) => Err(error),
            }
        }
    }

    fn connect(&self, wait: Duration) -> windows::core::Result<Step> {
        // SAFETY: `perform` dba o czas życia operacji.
        let result = self.perform(true, wait, |pipe, operation| unsafe {
            ConnectNamedPipe(pipe, Some(operation))
        });
        match result {
            // Druga strona połączyła się wcześniej, a w drugim przypadku
            // zdążyła już skończyć. Jej dane czekają w potoku.
            Err(error) if is(&error, ERROR_PIPE_CONNECTED) || is(&error, ERROR_NO_DATA) => {
                Ok(Step::Done(0))
            }
            other => other,
        }
    }

    /// Połączyć się może tylko proces z naszego zadania albo ten sam plik
    /// z Program Files, gdyby system uruchomił go poza zadaniem.
    fn is_ours(&self) -> bool {
        let mut id = 0;
        // SAFETY: wynik zapisujemy do zmiennej lokalnej.
        if unsafe { GetNamedPipeClientProcessId(raw(&self.pipe), &mut id) }.is_err() {
            return false;
        }
        // Swój proces poznajemy także po tym, jak skończył. Dopóki trzymamy
        // uchwyt, system nie nada jego numeru innemu.
        // SAFETY: uchwyt żyje razem z tą wartością.
        let own = unsafe { GetProcessId(raw(&self.process)) };
        if id == own || self.members().contains(&(id as usize)) {
            return true;
        }
        let same = image(id).is_some_and(|path| {
            let program = self.program.to_string_lossy().to_lowercase();
            path.to_lowercase() == program
        });
        if same {
            trace::note("usb-capture", "elevated USBPcapCMD runs outside our job");
        }
        same
    }

    fn members(&self) -> Vec<usize> {
        // Układ JOBOBJECT_BASIC_PROCESS_ID_LIST z miejscem na więcej numerów.
        #[repr(C)]
        #[derive(Default)]
        struct Members {
            assigned: u32,
            listed: u32,
            ids: [usize; 32],
        }
        let mut members = Members::default();
        // SAFETY: bufor ma podany rozmiar i układ oczekiwany przez system.
        let result = unsafe {
            QueryInformationJobObject(
                Some(raw(&self.job)),
                JobObjectBasicProcessIdList,
                (&raw mut members).cast(),
                size_of::<Members>() as u32,
                None,
            )
        };
        let listed = result.map_or(0, |()| members.listed as usize);
        members.ids[..listed.min(members.ids.len())].to_vec()
    }
}

fn image(id: u32) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: uchwyt zamyka OwnedHandle, a długość podajemy w znakach.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let process = OwnedHandle::from_raw_handle(process.0);
        let text = PWSTR(path.as_mut_ptr());
        QueryFullProcessImageNameW(raw(&process), PROCESS_NAME_WIN32, text, &mut length).ok()?;
    }
    String::from_utf16(&path[..length as usize]).ok()
}

impl Writer for Worker {
    fn read(&mut self, buffer: &mut [u8], wait: Duration) -> io::Result<Got> {
        if !self.linked {
            match self.connect(wait)? {
                Step::Timeout => return Ok(Got::Idle),
                Step::Gone => return Ok(Got::End),
                Step::Done(_) => {}
            }
            if !self.is_ours() {
                self.stranger = true;
                return Ok(Got::End);
            }
            self.linked = true;
        }
        // SAFETY: `perform` nie wraca, dopóki system może pisać do bufora.
        let result = self.perform(false, wait, |pipe, operation| unsafe {
            ReadFile(pipe, Some(buffer), None, Some(operation))
        });
        match result {
            Ok(Step::Done(0) | Step::Timeout | Step::Gone) => Ok(Got::Idle),
            Ok(Step::Done(length)) => Ok(Got::Data(length as usize)),
            Err(error) if is(&error, ERROR_BROKEN_PIPE) => Ok(Got::End),
            Err(error) => Err(error.into()),
        }
    }

    fn excuse(&mut self, recording: bool) -> Finish {
        if recording {
            return Finish::Interrupted;
        }
        if self.stranger {
            return Finish::Stranger;
        }
        // Druga kopia powstaje dopiero po zgodzie i otwiera potok wcześniej niż
        // sterownik. Brak połączenia oznacza więc brak zgody.
        match self.linked || super::is_elevated() {
            true => Finish::Driver,
            false => Finish::Refused,
        }
    }

    fn introduce(&mut self, at: Moment) -> Vec<u8> {
        let known = self.introduction.as_ref();
        known.map(|known| known.records(at)).unwrap_or_default()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // SAFETY: uchwyt zadania jest nasz, a w zadaniu są tylko procesy
        // uruchomione przez `spawn`. Sterownik kończy filtrowanie, gdy znika
        // uchwyt nagrywającego.
        let _ = unsafe { TerminateJobObject(raw(&self.job), 0) };
        let end = Instant::now() + FAREWELL;
        // Koniec potoku mówi, że system zamyka już uchwyty tego procesu, na
        // który z powodu jego uprawnień nie możemy poczekać.
        let mut rest = [0; 4096];
        while self.linked
            && Instant::now() < end
            && !matches!(self.read(&mut rest, FAREWELL / 20), Ok(Got::End) | Err(_))
        {}
        let left = end.saturating_duration_since(Instant::now()).as_millis() as u32;
        // SAFETY: uchwyt procesu żyje do końca wywołania.
        unsafe { WaitForSingleObject(raw(&self.process), left) };
    }
}
