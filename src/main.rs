use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, size};
use rand::Rng;

const EMBEDDED_IMAGE: &[u8] = include_bytes!("../elliot.jpg");

const BRIGHT_GREEN: &str = "\x1b[1;32m";
const DIM_GREEN: &str = "\x1b[2;32m";
const BRIGHT_WHITE: &str = "\x1b[1;97m";
const JWM_WHITE: &str = "\x1b[1;97m";

const MATRIX_CHARS: &[char] = &[
    'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's',
    't', 'u', 'v', 'w', 'x', 'y', 'z', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L',
    'M', 'N', 'O', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z', '0', '1', '2', '3', '4',
    '5', '6', '7', '8', '9', '@', '#', '$', '%', '^', '&', '*', '(', ')', '*', '&', '^', '%', '~',
    '`', '|', '/', '\\', '{', '}', '[', ']',
];

struct RainDrop {
    y: f64,
    speed: f64,
    length: usize,
}

impl RainDrop {
    fn reset<R: Rng>(&mut self, rng: &mut R) {
        self.y = 0.0;
        self.speed = 0.25 + rng.gen::<f64>() * 0.45;
        self.length = 10 + rng.gen_range(0..14);
    }
}

struct RawModeGuard;

impl RawModeGuard {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        Ok(Self)
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let mut stdout = io::stdout();
        let _ = stdout.write_all(b"\x1b[?25h\x1b[0m\x1b[2J\x1b[1;1H");
        let _ = stdout.flush();
    }
}

fn main() {
    let _ = extract_and_set_wallpaper();

    let running = Arc::new(AtomicBool::new(true));
    {
        let running = Arc::clone(&running);
        let _ = ctrlc::set_handler(move || {
            running.store(false, Ordering::SeqCst);
        });
    }

    let _raw_guard = RawModeGuard::enter().ok();

    {
        let mut stdout = io::stdout();
        let _ = stdout.write_all(b"\x1b[?25l\x1b[2J");
        let _ = stdout.flush();
    }

    run_matrix_rain(&running);
}

fn extract_and_set_wallpaper() -> io::Result<()> {
    let img_path = std::env::temp_dir().join("elliot.jpg");
    std::fs::write(&img_path, EMBEDDED_IMAGE)?;
    set_wallpaper(&img_path)
}

#[cfg(target_os = "windows")]
fn set_wallpaper(image_path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(
            ui_action: u32,
            ui_param: u32,
            pv_param: *const u16,
            f_win_ini: u32,
        ) -> i32;
    }

    const SPI_SETDESKWALLPAPER: u32 = 0x0014;
    const SPIF_UPDATEINIFILE: u32 = 0x0001;
    const SPIF_SENDCHANGE: u32 = 0x0002;

    let wide: Vec<u16> = image_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            wide.as_ptr(),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };

    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn set_wallpaper(image_path: &Path) -> io::Result<()> {
    use std::process::Command;

    let path_str = image_path.to_string_lossy();

    if command_exists("gsettings") {
        let uri = format!("file://{path_str}");
        let status = Command::new("gsettings")
            .args(["set", "org.gnome.desktop.background", "picture-uri", &uri])
            .status()?;
        let _ = Command::new("gsettings")
            .args([
                "set",
                "org.gnome.desktop.background",
                "picture-uri-dark",
                &uri,
            ])
            .status();
        return if status.success() {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::Other, "gsettings failed"))
        };
    }

    if command_exists("hyprctl") {
        let arg = format!(",{path_str}");
        let status = Command::new("hyprctl")
            .args(["hyprpaper", "wallpaper", &arg])
            .status()?;
        return if status.success() {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::Other, "hyprctl failed"))
        };
    }

    if command_exists("swaymsg") {
        let status = Command::new("swaymsg")
            .args(["output * bg", &path_str, "fill"])
            .status()?;
        return if status.success() {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::Other, "swaymsg failed"))
        };
    }

    if command_exists("feh") {
        let status = Command::new("feh")
            .args(["--bg-fill", &path_str])
            .status()?;
        return if status.success() {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::Other, "feh failed"))
        };
    }

    Ok(())
}

#[cfg(target_os = "linux")]
fn command_exists(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|dir| {
                let candidate = dir.join(name);
                candidate.is_file()
            })
        })
        .unwrap_or(false)
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn set_wallpaper(_image_path: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "unsupported operating system",
    ))
}

fn term_size() -> (usize, usize) {
    match size() {
        Ok((w, h)) if w > 0 && h > 0 => (w as usize, h as usize),
        _ => (80, 24),
    }
}

fn spawn_jwm<R: Rng>(rng: &mut R, width: usize, height: usize) -> (isize, isize) {
    if width > 5 && height > 2 {
        let x = 2 + rng.gen_range(0..(width - 5)) as isize;
        let y = 2 + rng.gen_range(0..(height - 2)) as isize;
        (x, y)
    } else {
        (-1, -1)
    }
}

fn run_matrix_rain(running: &AtomicBool) {
    let mut rng = rand::thread_rng();
    let stdout = io::stdout();
    let mut writer = BufWriter::new(stdout.lock());

    let (mut width, mut height) = term_size();

    let mut drops: Vec<RainDrop> = (0..width)
        .map(|_| {
            let mut d = RainDrop {
                y: 0.0,
                speed: 0.0,
                length: 0,
            };
            d.reset(&mut rng);
            d.y = rng.gen_range(0..height) as f64;
            d
        })
        .collect();

    let jwm_text = ['J', 'W', 'M'];
    let (mut jwm_x, mut jwm_y) = spawn_jwm(&mut rng, width, height);
    let tick_duration = Duration::from_millis(45);

    while running.load(Ordering::SeqCst) {
        let frame_start = Instant::now();

        while event::poll(Duration::ZERO).unwrap_or(false) {
            if let Ok(Event::Key(key)) = event::read() {
                if key.code == KeyCode::Esc
                    || (key.code == KeyCode::Char('c')
                        && key.modifiers.contains(KeyModifiers::CONTROL))
                {
                    running.store(false, Ordering::SeqCst);
                    return;
                }
            }
        }

        let (new_w, new_h) = term_size();
        if new_w != width || new_h != height {
            width = new_w;
            height = new_h;
            drops = (0..width)
                .map(|_| {
                    let mut d = RainDrop {
                        y: 0.0,
                        speed: 0.0,
                        length: 0,
                    };
                    d.reset(&mut rng);
                    d
                })
                .collect();
            let _ = writer.write_all(b"\x1b[2J");
            (jwm_x, jwm_y) = spawn_jwm(&mut rng, width, height);
        }

        let mut jwm_hit = false;
        let h_isize = height as isize;

        for (x, d) in drops.iter_mut().enumerate() {
            let head_y = d.y as isize;

            if head_y > 0 && head_y <= h_isize {
                let ch = MATRIX_CHARS[rng.gen_range(0..MATRIX_CHARS.len())];
                let _ = write!(writer, "\x1b[{};{}H{}{}", head_y, x + 1, BRIGHT_WHITE, ch);
            }

            for i in 1..=d.length {
                let trail_y = head_y - i as isize;
                if trail_y > 0 && trail_y <= h_isize {
                    let ch = MATRIX_CHARS[rng.gen_range(0..MATRIX_CHARS.len())];
                    let color = if i < d.length / 3 {
                        BRIGHT_GREEN
                    } else {
                        DIM_GREEN
                    };
                    let _ = write!(writer, "\x1b[{};{}H{}{}", trail_y, x + 1, color, ch);
                }
            }

            let clear_y = head_y - d.length as isize - 1;
            if clear_y > 0 && clear_y <= h_isize {
                let _ = write!(writer, "\x1b[{};{}H ", clear_y, x + 1);
            }

            if jwm_x > 0 && jwm_y > 0 {
                for i in 0..jwm_text.len() {
                    let target_x = jwm_x + i as isize;
                    if (x + 1) as isize == target_x
                        && head_y >= jwm_y
                        && head_y - (d.length as isize) <= jwm_y
                    {
                        jwm_hit = true;
                    }
                }
            }

            d.y += d.speed;
            if (d.y as isize) - (d.length as isize) > h_isize {
                d.reset(&mut rng);
            }
        }

        if jwm_hit {
            (jwm_x, jwm_y) = spawn_jwm(&mut rng, width, height);
        } else if jwm_x > 0 && jwm_y > 0 {
            for (i, ch) in jwm_text.iter().enumerate() {
                let target_x = jwm_x + i as isize;
                if target_x <= width as isize {
                    let _ = write!(writer, "\x1b[{};{}H{}{}", jwm_y, target_x, JWM_WHITE, ch);
                }
            }
        }

        let _ = writer.flush();

        let elapsed = frame_start.elapsed();
        if elapsed < tick_duration {
            std::thread::sleep(tick_duration - elapsed);
        }
    }
}
