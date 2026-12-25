//! The screens of this PC as pictures for another computer of the group. They are taken only while
//! a `Watch` exists and never written anywhere. A screen's next picture is taken only once the
//! viewer has shown the one before, so a slow connection gets fewer pictures and nothing piles up.

use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;
use windows::core::Interface;
use windows::Win32::Foundation::{E_ACCESSDENIED, HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};

use crate::proto::Frame;

/// Rows that are compared and sent together.
const BAND: usize = 128;
/// Columns that are compared together.
const STEP: usize = 8;
/// The time between two pictures of a screen, at least.
const PAUSE: Duration = Duration::from_millis(66);
/// A picture that gets larger than `LARGEST` is made again with the next quality, not smaller.
const QUALITY: [u8; 3] = [90, 70, 40];
const LARGEST: usize = 12 * 1024 * 1024;
const LOOK: Duration = Duration::from_millis(250);

/// Shows the screens until it is dropped.
pub struct Watch(Arc<Shared>);

struct Shared {
    out: UnboundedSender<Frame>,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    over: bool,
    /// Counts how often the screens were opened; pictures and answers name it.
    epoch: u32,
    /// The screens have to be opened again.
    again: bool,
    /// Screens whose last picture the viewer has not shown yet.
    busy: HashSet<u32>,
}

enum Turn {
    Take,
    Wait,
    End,
}

/// Windows lets a process open each screen once, so a new watch ends the one before.
static LATEST: Mutex<Weak<Shared>> = Mutex::new(Weak::new());
static OPEN: Mutex<()> = Mutex::new(());

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Watch {
    pub fn start(out: UnboundedSender<Frame>) -> Watch {
        let shared = Arc::new(Shared {
            out,
            state: Default::default(),
            changed: Condvar::new(),
        });
        let before = std::mem::replace(&mut *locked(&LATEST), Arc::downgrade(&shared));
        if let Some(before) = before.upgrade().filter(|b| !b.over()) {
            before.trouble("taken", "");
            before.end();
        }
        let watch = Watch(shared.clone());
        std::thread::spawn(move || shared.run());
        watch
    }

    /// The viewer has shown the last picture of a screen.
    pub fn shown(&self, screen: u32, epoch: u32) {
        let mut state = locked(&self.0.state);
        if state.epoch == epoch && state.busy.remove(&screen) {
            self.0.changed.notify_all();
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.end();
    }
}

impl Shared {
    fn end(&self) {
        locked(&self.state).over = true;
        self.changed.notify_all();
    }

    fn over(&self) -> bool {
        locked(&self.state).over
    }

    fn event(&self, name: &str, data: Value) {
        let _ = self
            .out
            .send(Frame::Json(json!({"event": name, "data": data})));
    }

    fn trouble(&self, kind: &str, text: &str) {
        self.event("trouble", json!({"kind": kind, "text": text}));
    }

    fn sleep(&self, time: Duration) {
        let state = locked(&self.state);
        drop(self.changed.wait_timeout_while(state, time, |s| !s.over));
    }

    /// Waits until the viewer has shown the last picture of a screen, for `LOOK` at most.
    fn turn(&self, screen: u32, epoch: u32) -> Turn {
        let ended = |s: &State| s.over || s.again || s.epoch != epoch;
        let (state, _) = self
            .changed
            .wait_timeout_while(locked(&self.state), LOOK, |s| {
                !ended(s) && s.busy.contains(&screen)
            })
            .unwrap_or_else(|e| e.into_inner());
        if ended(&state) {
            Turn::End
        } else if state.busy.contains(&screen) {
            Turn::Wait
        } else {
            Turn::Take
        }
    }

    fn run(&self) {
        let _one = locked(&OPEN);
        if self.over() {
            return;
        }
        exact_pixels();
        crate::log::note("shows its screens to another computer of the group");
        let _awake = crate::sleep::hold();
        let display = Display::follow();
        let mut told = None;
        while !self.over() {
            let trouble = if is_locked() {
                Some(("locked", String::new()))
            } else if display.is_off() {
                wake();
                Some(("off", String::new()))
            } else {
                self.show().err()
            };
            let wait = match trouble {
                None => 100,
                Some(_) => 1000,
            };
            if let Some((kind, text)) = trouble.as_ref().filter(|_| trouble != told) {
                self.trouble(kind, text);
            }
            told = trouble;
            self.sleep(Duration::from_millis(wait));
        }
        crate::log::note("shows its screens no more");
    }

    /// Shows the screens as they are now, until one of them changes or the watch ends.
    fn show(&self) -> Result<(), (&'static str, String)> {
        let screens = open_screens()?;
        let epoch = {
            let mut state = locked(&self.state);
            state.epoch += 1;
            state.again = false;
            state.busy.clear();
            state.epoch
        };
        let list: Vec<&Value> = screens.iter().map(|(about, _)| about).collect();
        self.event("screens", json!({"epoch": epoch, "list": list}));
        std::thread::scope(|scope| {
            for (id, (_, source)) in screens.into_iter().enumerate() {
                scope.spawn(move || {
                    self.stream(id as u32, epoch, source);
                    locked(&self.state).again = true;
                    self.changed.notify_all();
                });
            }
        });
        Ok(())
    }

    fn stream(&self, screen: u32, epoch: u32, mut source: Box<dyn Source>) {
        exact_pixels();
        let mut sent = Vec::new();
        let mut looked = Instant::now();
        let mut last: Option<Instant> = None;
        loop {
            if looked.elapsed() > Duration::from_secs(1) {
                looked = Instant::now();
                if source.gone() {
                    return;
                }
            }
            match self.turn(screen, epoch) {
                Turn::End => return,
                Turn::Wait => continue,
                Turn::Take => {}
            }
            if let Some(last) = last {
                std::thread::sleep(PAUSE.saturating_sub(last.elapsed()));
            }
            let began = Instant::now();
            let Ok(parts) = source.next(&mut sent) else {
                return;
            };
            if parts.is_empty() {
                continue;
            }
            last = Some(began);
            let data = pack(epoch, &sent, source.width(), &parts);
            let mut state = locked(&self.state);
            if state.over || state.epoch != epoch {
                return;
            }
            state.busy.insert(screen);
            drop(state);
            let tab = format!("s{screen}");
            if self.out.send(Frame::Output { tab, data }).is_err() {
                return;
            }
        }
    }
}

/// A part of a picture, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Part {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

/// Something that is shown: a screen, or a made-up one in tests.
trait Source: Send {
    fn width(&self) -> usize;
    /// Brings `sent` to what is shown now and returns the parts that changed.
    fn next(&mut self, sent: &mut Vec<u8>) -> Result<Vec<Part>, ()>;
    /// Whether it has to be opened again.
    fn gone(&self) -> bool;
}

/// Copies a picture over the one sent last and returns what differs, one part per band of rows.
fn update(sent: &mut Vec<u8>, now: &[u8], pitch: usize, width: usize, height: usize) -> Vec<Part> {
    let row = width * 4;
    let all = sent.len() != row * height;
    if all {
        sent.clear();
        sent.resize(row * height, 0);
    }
    let mut parts = Vec::new();
    for top in (0..height).step_by(BAND) {
        let bottom = (top + BAND).min(height);
        let (mut from, mut to) = if all { (0, width) } else { (width, 0) };
        for y in top..bottom {
            let new = &now[y * pitch..][..row];
            let old = &mut sent[y * row..][..row];
            if new == old {
                continue;
            }
            let differs = |(a, b): (&[u8], &[u8])| a != b;
            let mut steps = new.chunks(STEP * 4).zip(old.chunks(STEP * 4));
            if let Some(first) = steps.position(differs) {
                let last = steps.rposition(differs).map_or(first, |l| first + 1 + l);
                from = from.min(first * STEP);
                to = to.max((last + 1) * STEP).min(width);
            }
            old.copy_from_slice(new);
        }
        if from < to {
            parts.push(Part {
                x: from,
                y: top,
                w: to - from,
                h: bottom - top,
            });
        }
    }
    parts
}

fn jpeg(picture: &[u8], width: usize, part: Part, quality: u8) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(part.w * part.h * 4);
    for y in part.y..part.y + part.h {
        pixels.extend_from_slice(&picture[(y * width + part.x) * 4..][..part.w * 4]);
    }
    let mut out = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut out, quality);
    // Color in full resolution, or small colored text blurs.
    encoder.set_sampling_factor(jpeg_encoder::SamplingFactor::F_1_1);
    let done = encoder.encode(
        &pixels,
        part.w as u16,
        part.h as u16,
        jpeg_encoder::ColorType::Bgra,
    );
    if let Err(e) = done {
        crate::log::note(&format!("a part of a screen could not be packed: {e}"));
        return Vec::new();
    }
    out
}

/// The epoch, then every part as its place, its length and a JPEG.
fn pack(epoch: u32, picture: &[u8], width: usize, parts: &[Part]) -> Vec<u8> {
    let mut out = Vec::new();
    for quality in QUALITY {
        let next = AtomicUsize::new(0);
        let packed = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..parts.len().min(4) {
                scope.spawn(|| {
                    while let Some(part) = parts.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let jpeg = jpeg(picture, width, *part, quality);
                        locked(&packed).push((*part, jpeg));
                    }
                });
            }
        });
        out = epoch.to_le_bytes().to_vec();
        for (part, jpeg) in &*locked(&packed) {
            for n in [part.x, part.y, jpeg.len()] {
                out.extend_from_slice(&(n as u32).to_le_bytes());
            }
            out.extend_from_slice(jpeg);
        }
        if out.len() <= LARGEST {
            break;
        }
    }
    out
}

/// Has this thread see real pixels, whatever the scaling of a screen.
fn exact_pixels() {
    use windows::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Whether the user's session is locked.
fn is_locked() -> bool {
    use windows::Win32::System::RemoteDesktop::{
        WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW,
        WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
    };
    if fake() {
        return false;
    }
    let mut info = windows::core::PWSTR::null();
    let mut len = 0;
    unsafe {
        let asked = WTSQuerySessionInformationW(
            None,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut info,
            &mut len,
        );
        if asked.is_err() || info.is_null() {
            return false;
        }
        let known = len as usize >= std::mem::size_of::<WTSINFOEXW>();
        let flags = known.then(|| {
            let info = &*info.0.cast::<WTSINFOEXW>();
            info.Data.WTSInfoExLevel1.SessionFlags
        });
        WTSFreeMemory(info.0.cast());
        flags == Some(WTS_SESSIONSTATE_LOCK as i32)
    }
}

/// What Windows last said about the display: 0 is off.
static DISPLAY: AtomicU32 = AtomicU32::new(1);

/// Hears of the display going off and on until dropped.
struct Display(*mut std::ffi::c_void);

impl Display {
    fn follow() -> Display {
        use windows_sys::Win32::System::Power::{
            PowerSettingRegisterNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS,
            POWERBROADCAST_SETTING,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;
        const CONSOLE_DISPLAY_STATE: windows_sys::core::GUID =
            windows_sys::core::GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
        unsafe extern "system" fn heard(
            _: *const std::ffi::c_void,
            _: u32,
            setting: *const std::ffi::c_void,
        ) -> u32 {
            if let Some(setting) = unsafe { setting.cast::<POWERBROADCAST_SETTING>().as_ref() } {
                DISPLAY.store(setting.Data[0].into(), Ordering::Relaxed);
            }
            0
        }
        let mut to = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(heard),
            Context: std::ptr::null_mut(),
        };
        let mut handle = std::ptr::null_mut();
        DISPLAY.store(1, Ordering::Relaxed);
        unsafe {
            PowerSettingRegisterNotification(
                &CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_CALLBACK,
                (&mut to as *mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS).cast(),
                &mut handle,
            )
        };
        // Windows says right away how it is now.
        std::thread::sleep(Duration::from_millis(50));
        Display(handle)
    }

    fn is_off(&self) -> bool {
        DISPLAY.load(Ordering::Relaxed) == 0 && !fake()
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::System::Power::PowerSettingUnregisterNotification(
                    self.0 as isize,
                )
            };
        }
    }
}

/// Turns the display on again: only input does that once it is off, so the pointer moves by a pixel and back.
fn wake() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT,
    };
    let step = |dy| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dy,
                dwFlags: MOUSEEVENTF_MOVE,
                ..Default::default()
            },
        },
    };
    unsafe { SendInput(&[step(1), step(-1)], std::mem::size_of::<INPUT>() as i32) };
}

/// A screen, copied from the graphics card, so what a game draws is in it.
struct Screen {
    context: ID3D11DeviceContext,
    device: ID3D11Device,
    duplication: IDXGIOutputDuplication,
    copy: Option<ID3D11Texture2D>,
    width: usize,
    height: usize,
    opened: Instant,
    /// Whether a picture came yet.
    any: bool,
}

type Opened = (Value, Box<dyn Source>);

fn failed(e: windows::core::Error) -> (&'static str, String) {
    match e.code() {
        E_ACCESSDENIED => ("secure", String::new()),
        _ => ("failed", e.message()),
    }
}

/// Every screen that is part of the desktop. One that cannot be opened is left out while others can.
fn open_screens() -> Result<Vec<Opened>, (&'static str, String)> {
    if fake() {
        return Ok(vec![Fake::open(640, 360, 0), Fake::open(300, 500, 640)]);
    }
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.map_err(failed)?;
    let mut screens = Vec::new();
    let mut error = ("off", String::new());
    for a in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(a) }) else {
            break;
        };
        for o in 0.. {
            let Ok(output) = (unsafe { adapter.EnumOutputs(o) }) else {
                break;
            };
            let Ok(desc) = (unsafe { output.GetDesc() }) else {
                continue;
            };
            if !desc.AttachedToDesktop.as_bool() {
                continue;
            }
            let opened = output
                .cast::<IDXGIOutput1>()
                .and_then(|output| Screen::open(&adapter, &output, desc.DesktopCoordinates));
            match opened {
                Ok(screen) => screens.push(screen),
                Err(e) => {
                    crate::log::note(&format!("a screen could not be opened: {e}"));
                    error = failed(e);
                }
            }
        }
    }
    if screens.is_empty() {
        return Err(error);
    }
    screens.sort_by_key(|(about, _)| (about["x"].as_i64(), about["y"].as_i64()));
    Ok(screens)
}

impl Screen {
    fn open(
        adapter: &IDXGIAdapter1,
        output: &IDXGIOutput1,
        place: RECT,
    ) -> windows::core::Result<Opened> {
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?
        };
        let device: ID3D11Device = device.ok_or_else(windows::core::Error::empty)?;
        let context = context.ok_or_else(windows::core::Error::empty)?;
        let duplication = unsafe { output.DuplicateOutput(&device)? };
        let desc = unsafe { duplication.GetDesc() };
        // The picture comes as the screen is built, not as it is turned.
        let turned = match desc.Rotation.0 {
            2 => 90,
            3 => 180,
            4 => 270,
            _ => 0,
        };
        let (width, height) = (desc.ModeDesc.Width as usize, desc.ModeDesc.Height as usize);
        let about = json!({
            "x": place.left,
            "y": place.top,
            "width": place.right - place.left,
            "height": place.bottom - place.top,
            "turned": turned,
        });
        let screen = Screen {
            context,
            device,
            duplication,
            copy: None,
            width,
            height,
            opened: Instant::now(),
            any: false,
        };
        Ok((about, Box::new(screen)))
    }

    /// Copies what is shown into memory the processor can read. `false` if nothing new was drawn.
    fn take(&mut self) -> windows::core::Result<bool> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        unsafe {
            self.duplication
                .AcquireNextFrame(LOOK.as_millis() as u32, &mut info, &mut resource)?
        };
        let copied = match resource {
            Some(resource) if info.LastPresentTime != 0 || !self.any => {
                self.copy(&resource.cast()?).map(|()| true)
            }
            _ => Ok(false),
        };
        unsafe { self.duplication.ReleaseFrame()? };
        copied
    }

    fn copy(&mut self, picture: &ID3D11Texture2D) -> windows::core::Result<()> {
        if self.copy.is_none() {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { picture.GetDesc(&mut desc) };
            self.width = desc.Width as usize;
            self.height = desc.Height as usize;
            desc.MipLevels = 1;
            desc.ArraySize = 1;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.MiscFlags = 0;
            unsafe {
                self.device
                    .CreateTexture2D(&desc, None, Some(&mut self.copy))?
            };
        }
        if let Some(copy) = &self.copy {
            unsafe { self.context.CopyResource(copy, picture) };
        }
        Ok(())
    }

    fn read(&mut self, sent: &mut Vec<u8>) -> windows::core::Result<Vec<Part>> {
        let Some(copy) = &self.copy else {
            return Ok(Vec::new());
        };
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context
                .Map(copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?
        };
        let pitch = map.RowPitch as usize;
        let now = unsafe {
            std::slice::from_raw_parts(
                map.pData.cast::<u8>(),
                pitch * (self.height - 1) + self.width * 4,
            )
        };
        // Right after opening, Windows may hand out an empty picture before the real one.
        let empty = !self.any
            && self.opened.elapsed() < Duration::from_secs(2)
            && now.as_chunks::<4>().0.iter().all(|p| p[..3] == [0; 3]);
        let parts = if empty {
            Vec::new()
        } else {
            self.any = true;
            update(sent, now, pitch, self.width, self.height)
        };
        unsafe { self.context.Unmap(copy, 0) };
        Ok(parts)
    }
}

impl Source for Screen {
    fn width(&self) -> usize {
        self.width
    }

    fn next(&mut self, sent: &mut Vec<u8>) -> Result<Vec<Part>, ()> {
        match self.take() {
            Ok(true) => self.read(sent).map_err(drop),
            Ok(false) => Ok(Vec::new()),
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => Ok(Vec::new()),
            Err(_) => Err(()),
        }
    }

    fn gone(&self) -> bool {
        is_locked() || DISPLAY.load(Ordering::Relaxed) == 0
    }
}

/// Whether a test has made-up screens shown, as its machine may have none.
fn fake() -> bool {
    cfg!(debug_assertions) && std::env::var("SHELLRUNNER_SCREENS").as_deref() == Ok("fake")
}

/// A made-up screen on which one square changes its color.
struct Fake {
    width: usize,
    height: usize,
    count: u8,
}

impl Fake {
    fn open(width: usize, height: usize, x: usize) -> Opened {
        let about = json!({"x": x, "y": 0, "width": width, "height": height, "turned": 0});
        let count = 0;
        (
            about,
            Box::new(Fake {
                width,
                height,
                count,
            }),
        )
    }
}

impl Source for Fake {
    fn width(&self) -> usize {
        self.width
    }

    fn next(&mut self, sent: &mut Vec<u8>) -> Result<Vec<Part>, ()> {
        self.count = self.count.wrapping_add(40);
        let mut now = vec![200; self.width * self.height * 4];
        for y in 0..64 {
            now[y * self.width * 4..][..64 * 4].fill(self.count);
        }
        Ok(update(sent, &now, self.width * 4, self.width, self.height))
    }

    fn gone(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed_is_sent_again() {
        let (width, height) = (300, 200);
        let pitch = width * 4 + 12;
        let mut now = vec![7u8; pitch * height];
        let mut sent = Vec::new();
        let parts = update(&mut sent, &now, pitch, width, height);
        let whole = [(0, BAND), (BAND, height - BAND)].map(|(y, h)| Part {
            x: 0,
            y,
            w: width,
            h,
        });
        assert_eq!(parts, whole);
        assert!(update(&mut sent, &now, pitch, width, height).is_empty());
        for x in [20, 291] {
            now[150 * pitch + x * 4] = 9;
        }
        let part = Part {
            x: 16,
            y: BAND,
            w: width - 16,
            h: height - BAND,
        };
        assert_eq!(update(&mut sent, &now, pitch, width, height), [part]);
        assert_eq!(sent[(150 * width + 291) * 4], 9);
        assert!(update(&mut sent, &now, pitch, width, height).is_empty());
    }

    #[test]
    fn a_screen_waits_until_its_picture_was_shown_and_ends_with_the_watch() {
        let (out, _pictures) = tokio::sync::mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            out,
            state: Default::default(),
            changed: Condvar::new(),
        });
        let watch = Watch(shared.clone());
        assert!(matches!(shared.turn(0, 0), Turn::Take));
        locked(&shared.state).busy.insert(0);
        assert!(matches!(shared.turn(0, 0), Turn::Wait));
        assert!(matches!(shared.turn(1, 0), Turn::Take));
        watch.shown(0, 5);
        assert!(matches!(shared.turn(0, 0), Turn::Wait), "an old answer");
        watch.shown(0, 0);
        assert!(matches!(shared.turn(0, 0), Turn::Take));
        drop(watch);
        assert!(matches!(shared.turn(0, 0), Turn::End));
    }
}
