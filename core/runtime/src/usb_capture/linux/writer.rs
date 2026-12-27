//! Dwa źródła strumienia: pomocnik uruchomiony przez polkit albo odczyt we
//! własnym procesie, gdy administrator dał kontu dostęp do usbmon.

use std::io::{self, Read};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use ngine_usbmon::environment::{HELPER, PKEXEC};
use ngine_usbmon::helper::{Order, code};
use ngine_usbmon::{Recorder, Source, Usbmon};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;

use super::super::{Finish, Got, Writer};
use super::NO_AGENT;
use crate::trace;

/// Najwięcej pamięci na zdarzenia, których nie zabrała jeszcze wspólna kolejka.
const ROOM: usize = 4 << 20;
/// Pomocnik kończy się w kilka milisekund. Zapas jest na zwolnienie modułu.
const PATIENCE: Duration = Duration::from_millis(1500);
const LONGEST_LINE: usize = 512;

pub enum Worker {
    Helper(Box<Helper>),
    Direct(Box<Direct<Usbmon>>),
}

impl Worker {
    pub fn helper(order: &Order) -> Self {
        let mut command = Command::new(PKEXEC);
        // Bez agenta w terminalu, z którego ktoś uruchomił NGineHub: pytanie
        // czekałoby tam niezauważone, a program w tle by się zatrzymał.
        command.arg("--disable-internal-agent").arg(HELPER);
        command.args(order.arguments());
        // Powód odmowy poznajemy po treści komunikatu.
        command.env("LC_ALL", "C").current_dir("/");
        Self::Helper(Box::new(Helper::new(command)))
    }

    pub fn direct(recorder: Recorder<Usbmon>) -> Self {
        Self::Direct(Box::new(Direct::new(recorder)))
    }
}

impl Writer for Worker {
    fn shutdown(&mut self) -> io::Result<()> {
        match self {
            Self::Helper(helper) => helper.shutdown(),
            Self::Direct(direct) => direct.shutdown(),
        }
    }
    fn read(&mut self, buffer: &mut [u8], wait: Duration) -> io::Result<Got> {
        match self {
            Self::Helper(helper) => helper.read(buffer, wait),
            Self::Direct(direct) => direct.read(buffer, wait),
        }
    }

    fn excuse(&mut self, recording: bool) -> Finish {
        match self {
            Self::Helper(helper) => helper.excuse(recording),
            Self::Direct(direct) => direct.excuse(recording),
        }
    }

    fn lost(&mut self) -> Option<u64> {
        match self {
            Self::Helper(helper) => helper.lost(),
            Self::Direct(direct) => direct.lost(),
        }
    }
}

/// `true`, gdy coś jest gotowe, przed upływem czasu.
fn ready(fds: &mut [PollFd], until: Instant) -> io::Result<bool> {
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let left = Timespec::try_from(left).map_err(|_| io::ErrorKind::InvalidInput)?;
        match poll(fds, Some(&left)) {
            Err(Errno::INTR) => {}
            Err(error) => return Err(error.into()),
            Ok(count) => return Ok(count > 0),
        }
    }
}

struct Process {
    child: Child,
    /// Zamknięcie kończy nagrywanie. Nic tędy nie wysyłamy.
    input: Option<ChildStdin>,
    output: ChildStdout,
    errors: Option<ChildStderr>,
}

/// Proces uruchamiamy dopiero przy pierwszym odczycie, w wątku nagrywania.
/// `pkexec` ginie razem z wątkiem, który go uruchomił.
pub struct Helper {
    command: Command,
    process: Option<Process>,
    line: Vec<u8>,
    message: String,
    lost: Option<u64>,
}

impl Helper {
    pub fn new(mut command: Command) -> Self {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Self {
            command,
            process: None,
            line: Vec::new(),
            message: String::new(),
            lost: None,
        }
    }

    fn start(&mut self) -> io::Result<()> {
        let mut child = self.command.spawn()?;
        let input = child.stdin.take();
        let output = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let errors = child.stderr.take();
        self.process = Some(Process {
            child,
            input,
            output,
            errors,
        });
        Ok(())
    }

    /// Wiersz `lost N` albo komunikat dla człowieka.
    fn listen(&mut self, data: &[u8]) {
        for &byte in data {
            if byte != b'\n' {
                if self.line.len() < LONGEST_LINE {
                    self.line.push(byte);
                }
                continue;
            }
            let line = String::from_utf8_lossy(&self.line).trim().to_owned();
            self.line.clear();
            if let Some(count) = line.strip_prefix("lost ") {
                self.lost = count.parse().ok().or(self.lost);
            } else if self.message.is_empty() {
                self.message = line.chars().filter(|sign| !sign.is_control()).collect();
            }
        }
    }

    /// Czyta komunikaty, dopóki druga strona nie zamknie potoku.
    fn hear_out(&mut self, until: Instant) {
        while let Some(errors) = self.errors() {
            let mut fds = [PollFd::new(errors, PollFlags::IN)];
            if !ready(&mut fds, until).unwrap_or(false) {
                return;
            }
            self.hear();
        }
    }

    fn errors(&self) -> Option<&ChildStderr> {
        self.process.as_ref()?.errors.as_ref()
    }

    fn hear(&mut self) {
        let mut text = [0; 1024];
        let Some(process) = &mut self.process else {
            return;
        };
        let read = process.errors.as_mut().map(|errors| errors.read(&mut text));
        match read {
            Some(Ok(length)) if length > 0 => self.listen(&text[..length]),
            _ => process.errors = None,
        }
    }
}

impl Process {
    fn wait(&mut self, until: Instant) -> Option<ExitStatus> {
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                _ => return None,
            }
        }
    }
}

impl Writer for Helper {
    fn shutdown(&mut self) -> io::Result<()> {
        let Some(process) = self.process.as_mut() else {
            return Ok(());
        };
        // Po udzieleniu zgody pomocnik reaguje na EOF. Przed zgodą trzeba
        // również odwołać pkexec, który może nadal czekać na użytkownika.
        drop(process.input.take());
        if self.lost.is_none() {
            let _ = process.child.kill();
        }
        let until = Instant::now() + PATIENCE;
        self.hear_out(until);
        let Some(mut process) = self.process.take() else {
            return Ok(());
        };
        if process.wait(until).is_some() {
            return Ok(());
        }
        // Tylko w wątku przechwytującym. Nie oddajemy blokady urządzenia,
        // dopóki system nie potwierdzi zakończenia procesu.
        let _ = process.child.kill();
        drop(process.output);
        drop(process.errors);
        process.child.wait()?;
        Err(io::ErrorKind::TimedOut.into())
    }
    fn read(&mut self, buffer: &mut [u8], wait: Duration) -> io::Result<Got> {
        let until = Instant::now() + wait;
        if self.process.is_none() {
            self.start()?;
        }
        loop {
            let Some(process) = &self.process else {
                return Ok(Got::End);
            };
            let output = PollFd::new(&process.output, PollFlags::IN);
            let (data, errors) = match &process.errors {
                Some(errors) => {
                    let mut fds = [output, PollFd::new(errors, PollFlags::IN)];
                    ready(&mut fds, until)?;
                    (!fds[0].revents().is_empty(), !fds[1].revents().is_empty())
                }
                None => {
                    let mut fds = [output];
                    ready(&mut fds, until)?;
                    (!fds[0].revents().is_empty(), false)
                }
            };
            if errors {
                self.hear();
            }
            if data && let Some(process) = &mut self.process {
                return Ok(match process.output.read(buffer)? {
                    0 => Got::End,
                    length => {
                        // Zgoda była, więc okno autoryzacji działa.
                        NO_AGENT.store(false, Ordering::Relaxed);
                        Got::Data(length)
                    }
                });
            }
            if !errors {
                return Ok(Got::Idle);
            }
        }
    }

    fn excuse(&mut self, recording: bool) -> Finish {
        let until = Instant::now() + PATIENCE;
        self.hear_out(until);
        let status = self
            .process
            .as_mut()
            .and_then(|process| process.wait(until));
        let finish = reason(
            status.and_then(|status| status.code()),
            &self.message,
            recording,
        );
        NO_AGENT.store(finish == Finish::NoPrompt, Ordering::Relaxed);
        if !self.message.is_empty() {
            trace::error("usb-capture", &self.message);
        }
        finish
    }

    fn lost(&mut self) -> Option<u64> {
        self.lost
    }
}

/// `code` to kod pomocnika albo `pkexec`, gdy do uruchomienia nie doszło.
fn reason(code: Option<i32>, message: &str, recording: bool) -> Finish {
    match code {
        Some(code::GONE) => Finish::Unplugged,
        Some(code::TIME) => Finish::TimeLimit,
        Some(code::SIZE) => Finish::SizeLimit,
        _ if recording => Finish::Interrupted,
        // Okno zamknięto albo hasło było złe.
        Some(126) => Finish::Refused,
        // Wszystkie inne niepowodzenia `pkexec`. Rozróżnia je tylko tekst:
        // `Not authorized`, `No authentication agent found.` albo błąd D-Bus.
        Some(127) if message.contains("Not authorized") => Finish::Refused,
        Some(127) => Finish::NoPrompt,
        _ => Finish::Driver,
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() {
            trace::error("usb-capture", &format!("helper: {error}"));
        }
    }
}

pub struct Direct<S: Source> {
    recorder: Recorder<S>,
    data: Vec<u8>,
    given: usize,
    lost: u64,
    gone: bool,
}

impl<S: Source> Direct<S> {
    pub fn new(mut recorder: Recorder<S>) -> Self {
        Self {
            data: recorder.opening(),
            recorder,
            given: 0,
            lost: 0,
            gone: false,
        }
    }
}

impl<S: Source + Send + 'static> Writer for Direct<S> {
    fn read(&mut self, buffer: &mut [u8], wait: Duration) -> io::Result<Got> {
        let until = Instant::now() + wait;
        loop {
            let left = &self.data[self.given..];
            if !left.is_empty() {
                let length = left.len().min(buffer.len());
                buffer[..length].copy_from_slice(&left[..length]);
                self.given += length;
                return Ok(Got::Data(length));
            }
            if self.gone {
                return Ok(Got::End);
            }
            self.data.clear();
            self.given = 0;
            let mut fds = [PollFd::from_borrowed_fd(self.recorder.fd(), PollFlags::IN)];
            if !ready(&mut fds, until)? {
                return Ok(Got::Idle);
            }
            let batch = self.recorder.collect(&mut self.data, ROOM)?;
            self.lost += batch.lost;
            self.gone = batch.gone;
            // Na magistrali mówi ktoś inny. Czas i tak płynie.
            if self.data.is_empty() && Instant::now() >= until {
                return Ok(Got::Idle);
            }
        }
    }

    fn excuse(&mut self, _: bool) -> Finish {
        match self.gone {
            true => Finish::Unplugged,
            false => Finish::Interrupted,
        }
    }

    fn lost(&mut self) -> Option<u64> {
        Some(self.lost)
    }
}

#[cfg(test)]
mod tests;
