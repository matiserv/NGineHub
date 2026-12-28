//! Próby na prawdziwym sprzęcie, uruchamiane z wiersza poleceń.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use steelngine_core::config::{Config, Denoiser};
use steelngine_core::{Device, cable, catalog};
use steelngine_effect::{Share, share};

use crate::denoise::{self, HOP};
use crate::graph::Graph;
use crate::media::Player;
use crate::system::{self, Monitor};
use crate::wasapi::{self, Mode, Stream};
use crate::{devices as usb, sessions, streams};

pub fn run(args: &[&str]) -> Result<()> {
    match *args {
        ["--urzadzenia"] => devices(),
        ["--opoznienie", channel, output] => latency(channel, output),
        ["--nagraj", input, seconds, path] => record(input, seconds.parse()?, path.as_ref()),
        ["--glos", path] => voice(path.as_ref(), None),
        ["--glos", path, nvidia] => voice(path.as_ref(), Some(nvidia.into())),
        ["--odczyty"] => readings(),
        ["--kable"] => cables(),
        ["--sprzet"] => hardware(),
        ["--programy", output] => programs(output),
        ["--efekt", output, seconds] => effect(output, seconds.parse()?),
        ["--ton", output, seconds] => tone(output, seconds.parse()?, 0.001),
        ["--ton", output, seconds, level] => tone(output, seconds.parse()?, level.parse()?),
        _ => anyhow::bail!("nieznane polecenie: {}", args.join(" ")),
    }
}

fn programs(output: &str) -> Result<()> {
    wasapi::init_thread();
    let device = find(&wasapi::outputs()?, output)?;
    for (exe, volume) in sessions::list(&device.id)? {
        println!("{volume:.3}  {exe}");
    }
    Ok(())
}

/// Wirtualne kable i poziomy na obu ich końcach. Niczego nie gra ani nie nagrywa.
fn cables() -> Result<()> {
    wasapi::init_thread();
    for cable in cable::find(&wasapi::outputs()?, &wasapi::inputs()?) {
        let peak = |id: &str| -> Result<f32> {
            let meter = sessions::whole_meter(id)?;
            let mut peak = 0f32;
            for _ in 0..200 {
                peak = peak.max(unsafe { meter.GetPeakValue() }?);
                thread::sleep(Duration::from_millis(10));
            }
            Ok(peak)
        };
        let exit = cable.exit.as_ref();
        println!(
            "{} → {}",
            cable.entrance.name,
            exit.map_or("brak", |d| &d.name)
        );
        let far = exit.map(|d| peak(&d.id)).transpose()?;
        println!("  poziomy: {:.5} → {far:.5?}", peak(&cable.entrance.id)?);
    }
    Ok(())
}

/// Surowe poziomy programów i strumieni efektu, po jednym wierszu JSON na krok.
fn effect(output: &str, seconds: f32) -> Result<()> {
    wasapi::init_thread();
    wasapi::boost_thread();
    let device = find(&wasapi::outputs()?, output)?;
    let share = Share::open(&share::path()).context("efekt nie jest wpięty")?;
    let meters = sessions::meters(&device.id)?;
    let whole = sessions::whole_meter(&device.id)?;
    let (start, mut read) = (Instant::now(), HashMap::new());
    while start.elapsed().as_secs_f32() < seconds {
        let levels: Vec<_> = meters.iter().map(|(exe, read)| (exe, read())).collect();
        let mut streams = Vec::new();
        for stream in share.streams() {
            let last = read.insert((stream.slot, stream.owner), stream.count);
            let new = last.unwrap_or(stream.count)..stream.count;
            let peaks: Vec<_> = new.map(|n| share.peaks(stream.slot, n)).collect();
            streams.push((stream.slot, share.route(&stream) as u32, peaks));
        }
        let mix = unsafe { whole.GetPeakValue() }.unwrap_or(0.0);
        let at = start.elapsed().as_secs_f32() * 1000.0;
        println!(
            "{}",
            serde_json::json!({ "at": at, "mix": mix, "levels": levels, "streams": streams })
        );
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// Bardzo cichy ton: program, na którym można sprawdzić zmianę głośności.
fn tone(output: &str, seconds: f32, level: f32) -> Result<()> {
    ensure!((0.0..=0.05).contains(&level), "poziom od 0 do 0.05");
    wasapi::init_thread();
    let device = find(&wasapi::outputs()?, output)?;
    let stream = Stream::open(&device.id, Mode::Render)?;
    let (start, mut n) = (Instant::now(), 0u32);
    while start.elapsed().as_secs_f32() < seconds {
        stream.wait(Duration::from_millis(100));
        stream.write(|out| {
            for frame in out {
                *frame = [(n as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * level; 2];
                n = (n + 1) % 48_000;
            }
        })?;
    }
    Ok(())
}

/// To, co mogą pokazać ekrany.
fn readings() -> Result<()> {
    wasapi::init_thread();
    println!("{:?}", Player::new().ok().and_then(|p| p.track()));
    let mut monitor = Monitor::new();
    for _ in 0..3 {
        thread::sleep(Duration::from_secs(1));
        println!("{:?}", monitor.read(true));
    }
    println!("{:?}, bez ruchu {:?}", system::now(), system::idle());
    Ok(())
}

fn devices() -> Result<()> {
    wasapi::init_thread();
    for (title, list) in [
        ("Wyjścia", wasapi::outputs()?),
        ("Wejścia", wasapi::inputs()?),
    ] {
        println!("{title}:");
        for d in list {
            let mark = if d.is_virtual { "[wirtualne] " } else { "" };
            let periods = wasapi::periods(&d.id).unwrap_or_else(|e| format!("{e:#}"));
            let muted = match wasapi::is_muted(&d.id) {
                Ok(true) => " (wyciszone)",
                Ok(false) => "",
                Err(_) => " (stan wyciszenia nieznany)",
            };
            println!("  {mark}{}{muted}\n      {}\n      {periods}", d.name, d.id);
        }
    }
    Ok(())
}

fn find(list: &[Device], text: &str) -> Result<Device> {
    let wanted = text.to_lowercase();
    list.iter()
        .find(|d| d.id == text || d.name.to_lowercase().contains(&wanted))
        .cloned()
        .with_context(|| format!("nie ma urządzenia „{text}”"))
}

/// Odtwarza ciche kliknięcia na kanale i sprawdza, kiedy docierają do słuchawek.
fn latency(channel: &str, output: &str) -> Result<()> {
    wasapi::init_thread();
    let outputs = wasapi::outputs()?;
    let (channel, output) = (find(&outputs, channel)?, find(&outputs, output)?);
    println!("{} → {}", channel.name, output.name);

    let direct = clicks(&output, &output)?;
    println!("bez silnika:  {}", describe(&direct));

    let mut config = Config::default();
    config.channels.output = Some(output.id.clone());
    config.channels.game.device = Some(channel.id.clone());
    let graph = Graph::new(&config, (100, 100), Arc::new(|r| println!("  {r:?}")));
    thread::sleep(Duration::from_millis(500));
    let through = clicks(&channel, &output)?;
    println!("przez silnik: {}", describe(&through));
    println!(
        "silnik dokłada {:.1} ms, przerw: {}",
        median(&through) - median(&direct),
        graph.meters().dropouts
    );
    Ok(())
}

const CLICK: f32 = 0.02;

/// Czasy od wysłania kliknięcia do pojawienia się w miksie wyjścia, w ms.
fn clicks(play: &Device, listen: &Device) -> Result<Vec<f32>> {
    let start = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let listener = {
        let (id, stop) = (listen.id.clone(), stop.clone());
        thread::spawn(move || -> Result<Vec<f64>> {
            wasapi::init_thread();
            wasapi::boost_thread();
            let stream = Stream::open(&id, Mode::Loopback)?;
            let (mut heard, mut quiet) = (Vec::new(), 4800usize);
            while !stop.load(Relaxed) {
                stream.wait(Duration::from_millis(50));
                let now = start.elapsed().as_secs_f64() * 1000.0;
                stream.read(|frames| {
                    for (n, frame) in frames.iter().enumerate() {
                        if frame[0].abs() > CLICK * 0.4 {
                            if quiet >= 4800 {
                                // Paczka kończy się teraz, więc początek był wcześniej.
                                heard.push(now - (frames.len() - n) as f64 / 48.0);
                            }
                            quiet = 0;
                        } else {
                            quiet += 1;
                        }
                    }
                })?;
            }
            Ok(heard)
        })
    };

    wasapi::boost_thread();
    let stream = Stream::open(&play.id, Mode::Render)?;
    let mut sent = Vec::new();
    let mut next = 48_000 / 2;
    let mut clock = 0usize;
    while start.elapsed() < Duration::from_secs(6) {
        stream.wait(Duration::from_millis(50));
        let now = start.elapsed().as_secs_f64() * 1000.0;
        stream.write(|out| {
            for (n, frame) in out.iter_mut().enumerate() {
                if clock + n >= next && clock + n < next + 48 {
                    *frame = [CLICK; 2];
                    if clock + n == next {
                        sent.push(now + n as f64 / 48.0);
                    }
                }
            }
            clock += out.len();
            if clock >= next + 48 {
                // Nierówny odstęp, żeby trafiać w różne fazy buforów.
                next += 14_400 + (next * 7) % 480;
            }
        })?;
    }
    thread::sleep(Duration::from_millis(300));
    stop.store(true, Relaxed);
    let heard = listener.join().unwrap()?;
    let delays: Vec<f32> = sent
        .iter()
        .filter_map(|s| {
            heard
                .iter()
                .find(|h| **h >= s - 5.0 && **h < s + 250.0)
                .map(|h| (h - s) as f32)
        })
        .collect();
    ensure!(
        delays.len() * 10 >= sent.len() * 8,
        "dotarło {} z {} kliknięć",
        delays.len(),
        sent.len()
    );
    Ok(delays)
}

fn median(values: &[f32]) -> f32 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    sorted[sorted.len() / 2]
}

fn describe(values: &[f32]) -> String {
    let (min, max) = values
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    format!(
        "mediana {:.1} ms (od {min:.1} do {max:.1}, {} prób)",
        median(values),
        values.len()
    )
}

/// Nagrywa mikrofon do pliku WAV.
fn record(input: &str, seconds: u32, path: &Path) -> Result<()> {
    wasapi::init_thread();
    let device = find(&wasapi::inputs()?, input)?;
    println!("nagrywam {seconds} s: {}", device.name);
    let stream = Stream::open(&device.id, Mode::Capture)?;
    let mut samples = Vec::new();
    while samples.len() < seconds as usize * 48_000 {
        stream.wait(Duration::from_millis(100));
        stream.read(|frames| samples.extend(frames.iter().map(|f| (f[0] + f[1]) * 0.5)))?;
    }
    write_wav(path, &samples)
}

/// Czyści plik każdym dostępnym silnikiem i mierzy czas.
fn voice(path: &Path, nvidia: Option<PathBuf>) -> Result<()> {
    let raw = read_wav(path)?;
    let params = (&Config::default()).into();
    println!(
        "{:.1} s, poziom {}",
        raw.len() as f32 / 48_000.0,
        levels(&raw)
    );
    for kind in [Denoiser::Off, Denoiser::DeepFilter, Denoiser::Nvidia] {
        let result = streams::render_sample(&raw, params, kind, nvidia.clone());
        match result {
            Ok(clean) => {
                let out = path.with_file_name(format!(
                    "{}-{}.wav",
                    path.file_stem().unwrap_or_default().to_string_lossy(),
                    denoise::name(kind)
                ));
                write_wav(&out, &clean)?;
                println!(
                    "{:15} {}  → {}",
                    denoise::name(kind),
                    levels(&clean),
                    out.display()
                );
            }
            Err(error) => println!("{:15} {error:#}", denoise::name(kind)),
        }
    }
    let mut engine = denoise::load(Denoiser::DeepFilter, 1, None)?.context("brak silnika")?;
    let mut times: Vec<f32> = raw
        .as_chunks::<HOP>()
        .0
        .iter()
        .map(|block| {
            let mut voice: [f32; HOP] = *block;
            let started = Instant::now();
            let _ = engine.process(std::slice::from_mut(&mut voice));
            started.elapsed().as_secs_f32() * 1000.0
        })
        .collect();
    times.sort_by(f32::total_cmp);
    println!(
        "DeepFilterNet3 na ramkę 10 ms: mediana {:.2} ms, 99% {:.2} ms, najgorzej {:.2} ms",
        times[times.len() / 2],
        times[times.len() * 99 / 100],
        times[times.len() - 1]
    );
    Ok(())
}

/// Poziom cichych i głośnych fragmentów: pierwszy to tło, drugi mowa.
fn levels(samples: &[f32]) -> String {
    let mut blocks: Vec<f32> = samples
        .as_chunks::<HOP>()
        .0
        .iter()
        .map(|b| {
            10.0 * (b.iter().map(|x| x * x).sum::<f32>() / HOP as f32)
                .max(1e-12)
                .log10()
        })
        .collect();
    blocks.sort_by(f32::total_cmp);
    let at = |p: usize| blocks[(blocks.len() * p / 100).min(blocks.len() - 1)];
    format!("tło {:6.1} dB, głos {:6.1} dB", at(15), at(90))
}

fn write_wav(path: &Path, samples: &[f32]) -> Result<()> {
    let data = samples.len() as u32 * 4;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend(b"RIFF");
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(3u16.to_le_bytes()); // float
    out.extend(1u16.to_le_bytes());
    out.extend(48_000u32.to_le_bytes());
    out.extend(192_000u32.to_le_bytes());
    out.extend(4u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    samples.iter().for_each(|x| out.extend(x.to_le_bytes()));
    fs::write(path, out)?;
    Ok(())
}

/// Czyta WAV 48 kHz: 16 bitów albo float, dowolna liczba kanałów.
fn read_wav(path: &Path) -> Result<Vec<f32>> {
    let bytes = fs::read(path)?;
    ensure!(
        bytes.len() > 44 && &bytes[..4] == b"RIFF",
        "to nie jest plik WAV"
    );
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
    let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let (mut at, mut format) = (12, None);
    while at + 8 <= bytes.len() {
        let (name, len) = (&bytes[at..at + 4], u32_at(at + 4));
        let body = at + 8;
        if name == b"fmt " {
            ensure!(u32_at(body + 4) == 48_000, "plik musi mieć 48 kHz");
            format = Some((u16_at(body + 2).max(1), u16_at(body + 14)));
        } else if name == b"data" {
            let (channels, bits) = format.context("plik bez opisu formatu")?;
            let data = &bytes[body..(body + len).min(bytes.len())];
            let samples: Vec<f32> = match bits {
                16 => data
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
                    .collect(),
                32 => data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b))
                    .collect(),
                _ => anyhow::bail!("nieobsługiwane {bits} bitów"),
            };
            return Ok(samples
                .chunks_exact(channels)
                .map(|f| f.iter().sum::<f32>() / channels as f32)
                .collect());
        }
        at = body + len + len % 2;
    }
    anyhow::bail!("plik nie zawiera dźwięku")
}

/// Jakie urządzenia SteelSeries widać i ile kosztuje ich szukanie.
fn hardware() -> Result<()> {
    let timed = |name: &str| {
        let start = Instant::now();
        let found = usb::found();
        println!("{name}: {:.2} ms", start.elapsed().as_secs_f64() * 1000.0);
        found
    };
    for found in timed("Pierwsze szukanie") {
        let name = catalog::name(found.pid).unwrap_or("nieznane");
        println!(
            "{:04X} interfejs {} kolekcja {:04X} – {name} („{}”)",
            found.pid, found.interface, found.page, found.name
        );
    }
    thread::sleep(Duration::from_secs(11));
    timed("Bez zmian");
    timed("Bez zmian");
    println!("Nieobsługiwane: {:?}", usb::unknown());
    Ok(())
}
