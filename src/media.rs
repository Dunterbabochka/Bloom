use crate::convert::Format::{self, *};
use crate::convert::Progress;
use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Instant,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

// Only open local media. In particular, never follow a playlist disguised as a video.
const INPUT: &[&str] = &[
    "-protocol_whitelist",
    "file",
    "-format_whitelist",
    "mp3,wav,flac,mov,mp4,m4a,3gp,3g2,mj2,aac,ogg,matroska,webm,avi,asf",
    "-i",
];

#[cfg(feature = "bundled-ffmpeg")]
mod bundled;

#[derive(Clone, Default)]
pub struct Tools {
    #[cfg(feature = "bundled-ffmpeg")]
    extracted: std::sync::Arc<std::sync::Mutex<Option<bundled::Extracted>>>,
}

#[cfg(not(feature = "bundled-ffmpeg"))]
impl Tools {
    pub fn directory(&self) -> Result<Option<PathBuf>> {
        use std::env;

        let exe = env::current_exe()?;
        let path = env::var_os("PATH").unwrap_or_default();
        let dir = std::iter::once(exe.with_file_name(""))
            .chain(env::split_paths(&path).filter(|dir| dir.is_absolute()))
            .find(|dir| dir.join("ffmpeg.exe").is_file() && dir.join("ffprobe.exe").is_file());
        Ok(dir)
    }
}

fn command(program: PathBuf) -> Command {
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .args(["-hide_banner", "-v", "warning"]);
    cmd
}

#[derive(Deserialize)]
struct Stream {
    codec_type: String,
    channels: Option<u32>,
    sample_rate: Option<String>,
    bits_per_raw_sample: Option<String>,
}

impl Stream {
    fn pcm_codec(&self) -> &'static str {
        match self.bits_per_raw_sample.as_deref() {
            Some("24") => "pcm_s24le",
            Some("32") => "pcm_s32le",
            _ => "pcm_s16le",
        }
    }
}

struct Info {
    duration: Option<f64>,
    video: bool,
    audio: Vec<Stream>,
}

fn probe(dir: &Path, path: &Path) -> Result<Info> {
    let start = Instant::now();
    log_event!("PROBE reading {}", path.display());
    #[derive(Deserialize)]
    struct Container {
        duration: Option<String>,
    }
    #[derive(Deserialize)]
    struct Probe {
        streams: Vec<Stream>,
        format: Container,
    }
    let output = command(dir.join("ffprobe.exe"))
        .args([
            "-of",
            "json",
            "-show_entries",
            "format=duration,size,bit_rate:stream=codec_type,codec_name,width,height,avg_frame_rate,channels,sample_rate,bits_per_raw_sample",
        ])
        .args(INPUT)
        .arg(path)
        .output()
        .context("Не удалось запустить ffprobe.exe.")?;
    if !output.stderr.is_empty() {
        log_event!("FFPROBE {}", String::from_utf8_lossy(&output.stderr));
    }
    log_event!(
        "PROBE status={} elapsed={:?} {}",
        output.status,
        start.elapsed(),
        String::from_utf8_lossy(&output.stdout)
    );
    ensure!(
        output.status.success(),
        "Не удалось прочитать файл. Проверьте формат и целостность записи."
    );
    let data: Probe = serde_json::from_slice(&output.stdout)?;
    let duration = data
        .format
        .duration
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.);
    Ok(Info {
        duration,
        video: data.streams.iter().any(|s| s.codec_type == "video"),
        audio: data
            .streams
            .into_iter()
            .filter(|s| s.codec_type == "audio")
            .collect(),
    })
}

fn configure(cmd: &mut Command, info: &Info, target: Format, preset: usize) -> Result<()> {
    if target.is_video() {
        ensure!(info.video, "В файле нет видеодорожки.");
        // Uppercase V excludes attached album art. Silent clips are valid.
        cmd.args([
            "-map",
            "0:V:0",
            "-map",
            "0:a?",
            "-pix_fmt",
            "yuv420p",
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
        ]);
    } else {
        ensure!(!info.audio.is_empty(), "В файле нет звуковой дорожки.");
        cmd.args(["-map", "0:a:0", "-vn", "-map_chapters", "-1"]);
    }
    let fast = preset == 0;
    let codecs: &[&str] = match target {
        Mp3 => &[
            "-c:a",
            "libmp3lame",
            "-b:a",
            ["128k", "192k", "320k"][preset],
        ],
        Wav => &["-c:a", info.audio[0].pcm_codec(), "-rf64", "auto"],
        Flac => &["-c:a", "flac"],
        M4a => &["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"],
        Aac => &["-c:a", "aac", "-b:a", "192k", "-f", "adts"],
        Ogg => &["-c:a", "libvorbis", "-q:a", "5"],
        Opus => &["-c:a", "libopus", "-b:a", "128k"],
        Mp4 | Mkv | Mov => &[
            "-c:v",
            "libx264",
            "-preset",
            if fast { "ultrafast" } else { "veryfast" },
            "-crf",
            "20",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
        ],
        Webm => &[
            "-c:v",
            "libvpx-vp9",
            "-crf",
            "31",
            "-b:v",
            "0",
            "-cpu-used",
            if fast { "6" } else { "4" },
            "-row-mt",
            "1",
            "-c:a",
            "libopus",
            "-b:a",
            "128k",
        ],
        Avi => &[
            "-c:v",
            "mpeg4",
            "-q:v",
            "3",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "192k",
        ],
        Wmv => &["-c:v", "wmv2", "-q:v", "3", "-c:a", "wmav2", "-b:a", "192k"],
        _ => bail!("Неподдерживаемый формат."),
    };
    cmd.args(codecs);
    if fast {
        match target {
            Webm => {
                cmd.args([
                    "-deadline",
                    "realtime",
                    "-threads:v",
                    "8",
                    "-tile-columns",
                    "1",
                ]);
            }
            Avi | Wmv => {
                cmd.args(["-motion_est", "zero"]);
            }
            _ => {}
        }
    }
    if matches!(target, Mp4 | Mov) {
        cmd.args(["-movflags", "+faststart"]);
    }
    if matches!(target, Mp3 | Avi | Wmv) {
        // These audio encoders accept at most two channels. Keep mono sources mono.
        let tracks = if target == Mp3 {
            &info.audio[..1]
        } else {
            &info.audio
        };
        for (i, stream) in tracks.iter().enumerate() {
            if stream.channels.is_some_and(|n| n > 2) {
                cmd.arg(format!("-ac:a:{i}")).arg("2");
            }
            if !matches!(stream.sample_rate.as_deref(), Some("44100" | "48000")) {
                cmd.arg(format!("-ar:a:{i}")).arg("44100");
            }
        }
    }
    Ok(())
}

fn estimate(seconds: f64, duration: f64, elapsed: f64) -> Progress {
    let fraction = (seconds / duration).clamp(0., 1.);
    let remaining = (elapsed >= 2. && fraction > 0. && fraction < 1.)
        .then(|| (elapsed * (1. - fraction) / fraction).ceil() as u32);
    Progress {
        percent: 10 + (85. * fraction) as u8,
        remaining,
    }
}

#[test]
fn progress_estimate() {
    assert_eq!(estimate(0., 200., 5.), 10.into());
    assert_eq!(estimate(20., 200., 1.).remaining, None);
    assert_eq!(estimate(100., 200., 75.).remaining, Some(75));
    assert_eq!(estimate(210., 200., 80.), 95.into());
}

fn transcode(cmd: &mut Command, duration: Option<f64>, progress: &impl Fn(Progress)) -> Result<()> {
    // Read progress and diagnostics from one pipe so neither can block the encoder.
    log_event!("FFMPEG launch {cmd:?}");
    let mut child = cmd
        .stderr(Stdio::piped())
        .spawn()
        .context("Не удалось запустить ffmpeg.exe.")?;
    let start = Instant::now();
    log_event!("FFMPEG pid={} duration={duration:?}", child.id());
    let mut details = String::new();
    let mut stats = String::new();
    let mut last = 10;
    progress(last.into());
    let log = BufReader::new(child.stderr.take().unwrap());
    for line in log.split(b'\n').map_while(Result::ok) {
        let line = String::from_utf8_lossy(&line);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (key, value) = line.split_once('=').unwrap_or(("", ""));
        match key {
            "out_time_us" => {
                if let (Ok(us), Some(seconds)) = (value.parse::<u64>(), duration) {
                    let mut state =
                        estimate(us as f64 / 1e6, seconds, start.elapsed().as_secs_f64());
                    state.percent = state.percent.max(last);
                    last = state.percent;
                    progress(state);
                }
            }
            key if key.starts_with("stream_")
                || matches!(
                    key,
                    "frame"
                        | "fps"
                        | "bitrate"
                        | "total_size"
                        | "out_time"
                        | "speed"
                        | "dup_frames"
                        | "drop_frames"
                ) =>
            {
                stats.push(' ');
                stats.push_str(line);
            }
            "progress" => {
                log_event!(
                    "FFMPEG {value} progress={last}% elapsed={:.2}s{stats}",
                    start.elapsed().as_secs_f64()
                );
                stats.clear();
            }
            "out_time_ms" => {}
            _ => {
                log_event!("FFMPEG diagnostic {line}");
                if details.len() < 500 {
                    details.push('\n');
                    details.extend(line.chars().take(250));
                }
            }
        }
    }
    let status = child.wait()?;
    log_event!("FFMPEG {status} elapsed={:?}", start.elapsed());
    ensure!(
        status.success(),
        "FFmpeg не смог завершить конвертацию.{details}"
    );
    Ok(())
}

pub fn encode(
    tools: &Tools,
    source: &Path,
    dest: &Path,
    format: Format,
    target: Format,
    preset: usize,
    progress: &impl Fn(Progress),
) -> Result<()> {
    let Some(dir) = tools.directory()? else {
        if format == Wav && target == Mp3 {
            log_event!("AUDIO Windows fallback WAV -> MP3");
            return crate::audio::encode(source, dest, preset, &|p: u8| progress(p.into()));
        }
        bail!("Для конвертации нужны ffmpeg.exe и ffprobe.exe. Распакуйте их рядом с Bloom.exe.");
    };
    let input = probe(&dir, source)?;
    let mut cmd = command(dir.join("ffmpeg.exe"));
    cmd.args([
        "-nostdin",
        "-nostats",
        "-progress",
        "pipe:2",
        "-y",
        "-xerror",
        "-abort_on",
        "empty_output_stream",
    ])
    .args(INPUT)
    .arg(source);
    configure(&mut cmd, &input, target, preset)?;
    cmd.arg(dest);
    transcode(&mut cmd, input.duration, progress)?;
    progress(96.into());
    let output = probe(&dir, dest).context("Не удалось проверить результат конвертации.")?;
    let expected_audio = if target.is_video() {
        input.audio.len()
    } else {
        1
    };
    ensure!(
        output.video == target.is_video()
            && output.audio.len() == expected_audio
            && dest.metadata()?.len() > 0,
        "Проверка дорожек в итоговом файле не пройдена."
    );
    Ok(())
}
