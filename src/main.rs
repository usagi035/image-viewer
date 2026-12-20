#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{mem::size_of, os::windows::ffi::OsStrExt, path::PathBuf, ptr};
use windows::{
        core::{w, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM, COLORREF, GENERIC_ACCESS_RIGHTS},
        Graphics::{
            Gdi::{
                CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
                BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
                MonitorFromPoint, GetMonitorInfoW, MONITORINFO, MONITOR_DEFAULTTONEAREST,
                BLENDFUNCTION, AC_SRC_OVER, AC_SRC_ALPHA,
            },
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapDecoder,
                IWICFormatConverter, IWICImagingFactory, WICBitmapDitherTypeNone,
                WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
            },
        },
        System::{
            Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
            Shell::DragAcceptFiles,
            Input::KeyboardAndMouse::{VK_CONTROL, VK_ESCAPE, VK_R},
            WindowsAndMessaging::*,
        },
    },
};

struct App {
    pixels: Vec<u8>,
    image_w: i32,
    image_h: i32,
    width: i32,
    height: i32,
    moving: bool,
    resizing: bool,
    drag_pt: POINT,
    origin: POINT,
    aspect: f64,
}

unsafe fn load_image(path: &PathBuf) -> windows::core::Result<(Vec<u8>, i32, i32)> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let decoder: IWICBitmapDecoder = factory.CreateDecoderFromFilename(
        PCWSTR(wide.as_ptr()),
        None,
        GENERIC_ACCESS_RIGHTS(0x80000000),
        WICDecodeMetadataCacheOnDemand,
    )?;
    let frame = decoder.GetFrame(0)?;
    let converter: IWICFormatConverter = factory.CreateFormatConverter()?;
    converter.Initialize(
        &frame,
        &GUID_WICPixelFormat32bppPBGRA,
        WICBitmapDitherTypeNone,
        None,
        0.0,
        WICBitmapPaletteTypeCustom,
    )?;
    let mut w = 0u32;
    let mut h = 0u32;
    frame.GetSize(&mut w, &mut h)?;
    let (w, h) = (w as i32, h as i32);
    let stride = (w * 4) as u32;
    let mut pixels = vec![0u8; (stride * h as u32) as usize];
    converter.CopyPixels(ptr::null(), stride, &mut pixels)?;
    // Preserve transparent hit-testing while leaving the premultiplied color unchanged.
    for px in pixels.chunks_exact_mut(4) {
        if px[3] == 0 {
            px[3] = 1;
        }
    }
    Ok((pixels, w, h))
}

unsafe fn monitor_work_area() -> RECT {
    let mut pt = POINT::default();
    GetCursorPos(&mut pt).ok();
    let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if GetMonitorInfoW(monitor, &mut info).as_bool() { info.rcWork } else { RECT { left: 0, top: 0, right: 1920, bottom: 1080 } }
}

unsafe fn paint(hwnd: HWND, app: &App) {
    let screen = GetDC(HWND::default());
    let dc = CreateCompatibleDC(screen);
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: app.width,
        biHeight: -app.height, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0,
        ..Default::default()
    };
    let mut bits: *mut std::ffi::c_void = ptr::null_mut();
    if let Ok(bmp) = windows::Win32::Graphics::Gdi::CreateDIBSection(
        screen, &bmi, DIB_RGB_COLORS, &mut bits, None, 0,
    ) {
        let output = std::slice::from_raw_parts_mut(bits as *mut u8, (app.width * app.height * 4) as usize);
        for y in 0..app.height {
            let sy = (y as i64 * app.image_h as i64 / app.height as i64) as i32;
            for x in 0..app.width {
                let sx = (x as i64 * app.image_w as i64 / app.width as i64) as i32;
                let src = ((sy * app.image_w + sx) * 4) as usize;
                let dst = ((y * app.width + x) * 4) as usize;
                output[dst..dst + 4].copy_from_slice(&app.pixels[src..src + 4]);
            }
        }
        let old = SelectObject(dc, HGDIOBJ(bmp.0));
        let mut blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok();
        let pos = POINT { x: rect.left, y: rect.top };
        let size = SIZE { cx: app.width, cy: app.height };
        let _ = UpdateLayeredWindow(hwnd, screen, Some(&pos), Some(&size), dc, Some(&POINT::default()), COLORREF(0), Some(&mut blend), ULW_ALPHA);
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
    }
    let _ = DeleteDC(dc);
    let _ = ReleaseDC(HWND::default(), screen);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    match msg {
        WM_NCHITTEST if !state.is_null() => {
            let app = &*state;
            let x = (lp.0 as i16) as i32;
            let y = ((lp.0 >> 16) as i16) as i32;
            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect).ok();
            let (lx, ly) = (x - rect.left, y - rect.top);
            let edge = 10.min(app.width / 5).min(app.height / 5);
            let left = lx < edge;
            let right = lx >= app.width - edge;
            let top = ly < edge;
            let bottom = ly >= app.height - edge;
            let hit = match (left, right, top, bottom) {
                (true, _, true, _) => HTTOPLEFT, (_, true, true, _) => HTTOPRIGHT,
                (true, _, _, true) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT,
                (true, _, _, _) => HTLEFT, (_, true, _, _) => HTRIGHT,
                (_, _, true, _) => HTTOP, (_, _, _, true) => HTBOTTOM,
                _ => HTCAPTION,
            };
            LRESULT(hit as isize)
        }
        WM_LBUTTONDBLCLK | WM_NCLBUTTONDBLCLK => { let _ = DestroyWindow(hwnd); LRESULT(0) }
        WM_KEYDOWN if wp.0 as u32 == VK_ESCAPE.0 as u32 => { let _ = DestroyWindow(hwnd); LRESULT(0) }
        WM_KEYDOWN if wp.0 as u32 == VK_R.0 as u32 && !state.is_null() => {
            let app = &*state;
            let height = ((app.width as f64 / app.aspect).round() as i32).max(32);
            let _ = SetWindowPos(hwnd, HWND::default(), 0, 0, app.width, height, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        WM_SIZE if !state.is_null() => {
            let app = &mut *state;
            app.width = (lp.0 as u16 as i32).max(32);
            app.height = ((lp.0 >> 16) as u16 as i32).max(32);
            paint(hwnd, app);
            LRESULT(0)
        }
        WM_SIZING if !state.is_null() => {
            if windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(VK_CONTROL.0 as i32) & i16::MIN == 0 {
                let app = &*state;
                let rect = &mut *(lp.0 as *mut RECT);
                let width = (rect.right - rect.left).max(32);
                let height = (rect.bottom - rect.top).max(32);
                match wp.0 as u32 {
                    WMSZ_LEFT | WMSZ_RIGHT => {
                        let adjusted_height = ((width as f64 / app.aspect).round() as i32).max(32);
                        let center = (rect.top + rect.bottom) / 2;
                        rect.top = center - adjusted_height / 2;
                        rect.bottom = rect.top + adjusted_height;
                    }
                    WMSZ_TOP | WMSZ_BOTTOM => {
                        let adjusted_width = ((height as f64 * app.aspect).round() as i32).max(32);
                        let center = (rect.left + rect.right) / 2;
                        rect.left = center - adjusted_width / 2;
                        rect.right = rect.left + adjusted_width;
                    }
                    WMSZ_TOPLEFT => {
                        rect.left = rect.right - width;
                        rect.top = rect.bottom - ((width as f64 / app.aspect).round() as i32).max(32);
                    }
                    WMSZ_TOPRIGHT => {
                        rect.right = rect.left + width;
                        rect.top = rect.bottom - ((width as f64 / app.aspect).round() as i32).max(32);
                    }
                    WMSZ_BOTTOMLEFT => {
                        rect.left = rect.right - width;
                        rect.bottom = rect.top + ((width as f64 / app.aspect).round() as i32).max(32);
                    }
                    WMSZ_BOTTOMRIGHT => {
                        rect.right = rect.left + width;
                        rect.bottom = rect.top + ((width as f64 / app.aspect).round() as i32).max(32);
                    }
                    _ => {}
                }
            }
            LRESULT(1)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
        WM_DROPFILES => { windows::Win32::UI::Shell::DragFinish(windows::Win32::UI::Shell::HDROP(wp.0 as _)); LRESULT(0) }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let mut args = std::env::args_os().skip(1);
        let first = match args.next() {
            Some(path) => PathBuf::from(path),
            None => { MessageBoxW(None, w!("画像ファイルを指定してください。"), w!("usagi image viewer"), MB_ICONERROR | MB_OK); CoUninitialize(); return Ok(()); }
        };
        if !first.is_file() {
            MessageBoxW(None, w!("指定された画像ファイルを開けません。"), w!("usagi image viewer"), MB_ICONERROR | MB_OK);
            CoUninitialize(); return Ok(());
        }
        for arg in args {
            if let Ok(exe) = std::env::current_exe() { let _ = std::process::Command::new(exe).arg(arg).spawn(); }
        }
        let (pixels, image_w, image_h) = match load_image(&first) {
            Ok(image) => image,
            Err(_) => { MessageBoxW(None, w!("画像ファイルを読み込めません。"), w!("usagi image viewer"), MB_ICONERROR | MB_OK); CoUninitialize(); return Ok(()); }
        };
        let work = monitor_work_area();
        let max_w = (work.right - work.left) / 4;
        let max_h = (work.bottom - work.top) / 4;
        let scale = (max_w as f64 / image_w as f64).min(max_h as f64 / image_h as f64).min(1.0);
        let (width, height) = ((image_w as f64 * scale).round() as i32, (image_h as f64 * scale).round() as i32);
        let mut app = Box::new(App { pixels, image_w, image_h, width, height, moving: false, resizing: false, drag_pt: POINT::default(), origin: POINT::default(), aspect: image_w as f64 / image_h as f64 });
        let instance = GetModuleHandleW(None)?.into();
        let class = w!("UsagiImageViewer");
        let icon = LoadImageW(instance, PCWSTR(1usize as *const u16), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE)?;
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance, lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, hIcon: windows::Win32::UI::WindowsAndMessaging::HICON(icon.0), style: CS_DBLCLKS, ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_APPWINDOW, class, w!("usagi image viewer"), WS_POPUP | WS_THICKFRAME,
            work.left + (work.right-work.left-width)/2, work.top+(work.bottom-work.top-height)/2, width, height, None, None, instance, None);
        let hwnd = hwnd?;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *app as *mut App) as isize);
        DragAcceptFiles(hwnd, true);
        paint(hwnd, &app);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() { let _ = TranslateMessage(&msg); let _ = DispatchMessageW(&msg); }
        CoUninitialize();
    }
    Ok(())
}
