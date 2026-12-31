//! Seeing and pointing: what is on screen (through Windows UI Automation,
//! the accessibility interface screen readers use), moving the real mouse
//! cursor, clicking and scrolling, and turning PDF pages into pictures.
//!
//! UI Automation lets the AI find a button, link, tab or text box by its
//! name ("Send", "Type a message", "Address and search bar") in any app,
//! including the pages inside the user's own browser, without guessing
//! pixels. Checked on Windows 11 with Chrome 158, the new Teams and File
//! Explorer. Everything here runs on Windows only; other systems get stubs.

use serde::Serialize;

/// One thing on screen the AI can point at.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Element {
    /// Number the AI refers to it by (1-based, valid until the next look).
    pub id: usize,
    /// "button", "link", "edit", "tab", "item", "menu item", "checkbox"…
    pub kind: &'static str,
    pub name: String,
    /// Current text, for text boxes.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// Centre on screen, in physical pixels.
    pub x: i32,
    pub y: i32,
    #[serde(skip)]
    pub width: i32,
    #[serde(skip)]
    pub height: i32,
}

/// Which UI Automation control types are worth showing, and their names.
pub fn kind_name(control_type: i32) -> Option<&'static str> {
    Some(match control_type {
        50000 => "button",
        50002 => "checkbox",
        50003 => "combo box",
        50004 => "edit",
        50005 => "link",
        50007 => "list item",
        50011 => "menu item",
        50013 => "radio button",
        50015 => "slider",
        50019 => "tab",
        50024 => "tree item",
        50029 => "data item",
        50030 => "document",
        50031 => "split button",
        _ => return None,
    })
}

/// Turn the raw list into what the AI sees: on-screen, named (or a text
/// box), matching the optional query, at most `limit`, numbered.
pub fn shape(raw: Vec<(i32, String, String, [i32; 4])>, query: &str, limit: usize) -> Vec<Element> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<Element> = Vec::new();
    for (ct, name, value, [l, t, r, b]) in raw {
        let Some(kind) = kind_name(ct) else { continue };
        let name = name.trim().replace(['\n', '\r'], " ");
        if (name.is_empty() && kind != "edit") || r - l < 2 || b - t < 2 {
            continue;
        }
        // Off-screen or minimised windows report coordinates near -32000.
        if l < -10_000 || t < -10_000 {
            continue;
        }
        if !q.is_empty() && !name.to_lowercase().contains(&q) && !value.to_lowercase().contains(&q)
        {
            continue;
        }
        if out.iter().any(|e| {
            e.name == name
                && e.kind == kind
                && (e.x - (l + r) / 2).abs() < 4
                && (e.y - (t + b) / 2).abs() < 4
        }) {
            continue; // the same control reported twice (outer and inner)
        }
        out.push(Element {
            id: out.len() + 1,
            kind,
            name: name.chars().take(120).collect(),
            value: value.chars().take(200).collect(),
            x: (l + r) / 2,
            y: (t + b) / 2,
            width: r - l,
            height: b - t,
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// The control that attaches a file in chat and mail apps.
pub fn is_attach_label(label: &str) -> bool {
    let l = label.to_lowercase();
    [
        "attach",
        "paperclip",
        "add files",
        "add a file",
        "upload a file",
        "insert file",
    ]
    .iter()
    .any(|w| l.contains(w))
}

/// The menu choice that picks a file from this computer.
pub fn is_local_upload_label(label: &str) -> bool {
    let l = label.to_lowercase();
    [
        "this device",
        "your computer",
        "this computer",
        "from computer",
        "this pc",
        "browse",
    ]
    .iter()
    .any(|w| l.contains(w))
        && !l.contains("cloud")
}

/// Labels on a button or link that mean "this sends, deletes, buys or
/// otherwise commits something". Clicking one waits for the user's OK.
pub fn is_consequential_label(label: &str) -> bool {
    const WORDS: &[&str] = &[
        "sell",
        "withdraw",
        "book",
        "reserve",
        "reset",
        "finish",
        "repost",
        "retweet",
        "tweet",
        "invite",
        "register",
        "enroll",
        "cancel order",
        "cancel subscription",
        "cancel booking",
        "end call",
        "upload",
        "allow",
        "authorize",
        "authorise",
        "grant",
        "agree",
        "yes",
        "ok",
        "continue",
        "commit",
        "join",
        "call",
        "update",
        "send",
        "post",
        "publish",
        "submit",
        "reply",
        "forward",
        "share",
        "delete",
        "remove",
        "discard",
        "erase",
        "trash",
        "archive",
        "buy",
        "purchase",
        "pay",
        "checkout",
        "check out",
        "order",
        "place order",
        "subscribe",
        "unsubscribe",
        "donate",
        "transfer",
        "confirm",
        "approve",
        "accept",
        "decline",
        "sign",
        "install",
        "uninstall",
        "run",
        "deploy",
        "merge",
        "close account",
        "log out",
        "sign out",
        "save",
    ];
    let l = label.to_lowercase();
    let words: Vec<&str> = l
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    WORDS.iter().any(|w| {
        if w.contains(' ') {
            l.contains(w)
        } else {
            words.iter().any(|x| x == w)
        }
    })
}

#[cfg(windows)]
mod imp {
    use super::{shape, Element};
    use std::{mem::size_of, thread::sleep, time::Duration};
    use windows::core::{Interface, HSTRING};
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation8, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
        IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern, IUIAutomationValuePattern,
        TreeScope_Descendants, UIA_InvokePatternId, UIA_SelectionItemPatternId,
        UIA_TogglePatternId, UIA_ValuePatternId,
    };
    use windows::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE,
        MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE,
        MOUSEEVENTF_MOVE_NOCOALESCE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS, VK_CONTROL,
        VK_LBUTTON, VK_RBUTTON,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowRect, SetCursorPos,
        SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };

    /// UI Automation, cursor positions and screenshots all in physical
    /// pixels, whatever the display scaling.
    fn physical_pixels() {
        unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }

    fn automation() -> Result<IUIAutomation, String> {
        unsafe {
            // Either apartment works for these calls; keep whatever the
            // thread already has.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("Windows UI Automation is not available: {e}"))
        }
    }

    /// The named elements in a window (the one in front when `window` is 0).
    pub fn list_elements(window: isize, query: &str, limit: usize) -> Result<Vec<Element>, String> {
        physical_pixels();
        let uia = automation()?;
        unsafe {
            let hwnd = if window == 0 {
                GetForegroundWindow()
            } else {
                HWND(window as *mut _)
            };
            let root = uia
                .ElementFromHandle(hwnd)
                .map_err(|e| format!("Could not read that window: {e}"))?;
            let all = root
                .FindAll(
                    TreeScope_Descendants,
                    &uia.CreateTrueCondition().map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
            let n = all.Length().unwrap_or(0).min(4000);
            let mut raw = Vec::with_capacity(n as usize);
            for i in 0..n {
                let Ok(e) = all.GetElement(i) else { continue };
                let ct = e.CurrentControlType().map(|c| c.0).unwrap_or(0);
                if super::kind_name(ct).is_none()
                    || e.CurrentIsPassword().map_or(true, |v| v.as_bool())
                {
                    continue;
                }
                let name = e
                    .CurrentName()
                    .map(|b| b.display().to_string())
                    .unwrap_or_default();
                let value = if ct == 50004 {
                    e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .and_then(|v| v.CurrentValue())
                        .map(|b| b.display().to_string())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let Ok(r) = e.CurrentBoundingRectangle() else {
                    continue;
                };
                raw.push((ct, name, value, [r.left, r.top, r.right, r.bottom]));
            }
            Ok(shape(raw, query, limit))
        }
    }

    pub fn teams_composer(
        window: isize,
        body: &str,
        send: bool,
        previous: &str,
        valid: impl Fn() -> Result<(), String>,
        on_submit: impl Fn(),
    ) -> Result<String, String> {
        let uia = automation()?;
        unsafe {
            let root = uia
                .ElementFromHandle(HWND(window as *mut _))
                .map_err(|e| e.to_string())?;
            let all = root
                .FindAll(
                    TreeScope_Descendants,
                    &uia.CreateTrueCondition().map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
            let mut editors = Vec::new();
            let mut buttons = Vec::new();
            for i in 0..all.Length().unwrap_or(0).min(4000) {
                let Ok(e) = all.GetElement(i) else { continue };
                if !e.CurrentIsEnabled().is_ok_and(|b| b.as_bool())
                    || !e.CurrentIsOffscreen().is_ok_and(|b| !b.as_bool())
                {
                    continue;
                }
                let name = e
                    .CurrentName()
                    .map(|s| s.display().to_string().to_lowercase())
                    .unwrap_or_default();
                let kind = e.CurrentControlType().map(|t| t.0).unwrap_or(0);
                if kind == 50004
                    && ["type a message", "type a message here", "message"].contains(&name.as_str())
                    && e.CurrentIsPassword().is_ok_and(|v| !v.as_bool())
                {
                    editors.push(e);
                } else if send
                    && kind == 50000
                    && ["send", "send (ctrl+enter)"].contains(&name.as_str())
                {
                    buttons.push(e);
                }
            }
            let [editor] = editors.as_slice() else {
                return Err("Could not identify one writable Teams composer. Your draft is available to copy.".into());
            };
            let value = editor.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).map_err(|_|"This Teams editor does not expose a verifiable value. Copy the draft into the conversation.")?;
            let read = || {
                value
                    .CurrentValue()
                    .map(|v| v.display().to_string().replace("\r\n", "\n"))
                    .map_err(|e| e.to_string())
            };
            if send {
                let [button] = buttons.as_slice() else {
                    return Err("Open the conversation and use its Send button.".into());
                };
                let invoke = button
                    .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    .map_err(|e| e.to_string())?;
                valid()?;
                crate::local::composer_gate(&read()?, previous, body, true)?;
                // The window and the text, again, in the moment before the press.
                valid()?;
                on_submit();
                invoke.Invoke().map_err(|_| {
                    "Delivery is uncertain. Check the conversation before trying again."
                })?;
                return Ok("Send requested. Check the conversation for delivery.".into());
            }
            valid()?;
            crate::local::composer_gate(&read()?, previous, body, false)?;
            valid()?;
            value
                .SetValue(&windows::core::BSTR::from(body))
                .map_err(|e| e.to_string())?;
            valid()?;
            if read()? != crate::local::normalize_draft(body) {
                return Err(
                    "Insertion could not be verified. Check the conversation before retrying."
                        .into(),
                );
            }
            Ok("Draft verified in Teams.".into())
        }
    }

    pub fn focused_at(x: i32, y: i32) -> bool {
        physical_pixels();
        let Ok(uia) = automation() else { return false };
        unsafe {
            let Ok(target) = uia.ElementFromPoint(POINT { x, y }) else {
                return false;
            };
            let Ok(focused) = uia.GetFocusedElement() else {
                return false;
            };
            uia.CompareElements(&target, &focused)
                .is_ok_and(|same| same.as_bool())
        }
    }

    /// The nearest control around `e` that has a name.
    unsafe fn named_parent(
        uia: &IUIAutomation,
        e: &IUIAutomationElement,
    ) -> Option<(String, &'static str)> {
        let walker = uia.ControlViewWalker().ok()?;
        let mut cur = e.clone();
        for _ in 0..3 {
            cur = walker.GetParentElement(&cur).ok()?;
            let kind = super::kind_name(cur.CurrentControlType().ok()?.0);
            let name = cur.CurrentName().ok()?.display().to_string();
            if let (Some(kind), false) = (kind, name.trim().is_empty()) {
                return Some((name, kind));
            }
        }
        None
    }

    /// Whether the point lies on a control with this name and kind, counting
    /// the controls around what is directly under it: a list entry with a
    /// button of its own inside is listed twice, at the same place.
    pub fn is_part_of(x: i32, y: i32, name: &str, kind: &str) -> bool {
        physical_pixels();
        let find = || unsafe {
            let uia = automation().ok()?;
            let walker = uia.ControlViewWalker().ok()?;
            let mut cur = uia.ElementFromPoint(POINT { x, y }).ok()?;
            for _ in 0..4 {
                let here = cur.CurrentName().ok()?.display().to_string();
                if here.to_lowercase() == name.to_lowercase()
                    && super::kind_name(cur.CurrentControlType().ok()?.0) == Some(kind)
                {
                    return Some(());
                }
                cur = walker.GetParentElement(&cur).ok()?;
            }
            None
        };
        find().is_some()
    }

    /// The name and kind of whatever is under a screen point.
    pub fn element_at(x: i32, y: i32) -> Option<(String, &'static str)> {
        physical_pixels();
        let uia = automation().ok()?;
        unsafe {
            let e = uia.ElementFromPoint(POINT { x, y }).ok()?;
            let name = e
                .CurrentName()
                .map(|b| b.display().to_string())
                .unwrap_or_default();
            let kind = super::kind_name(e.CurrentControlType().ok()?.0).unwrap_or("area");
            // An unnamed picture inside a button: the button is what the
            // click is about (Paint's shapes, most icon buttons).
            let (name, kind) = if name.trim().is_empty() {
                named_parent(&uia, &e).unwrap_or((name, kind))
            } else {
                (name, kind)
            };
            // `press_at` may press a parent (an icon inside a Send button),
            // so a parent that sends, deletes or buys names the click.
            let decides = |label: &str| {
                super::is_consequential_label(label) || crate::actions::is_irreversible_label(label)
            };
            if !decides(&name) {
                if let Ok(walker) = uia.ControlViewWalker() {
                    let mut cur = e.clone();
                    for _ in 0..2 {
                        let Ok(parent) = walker.GetParentElement(&cur) else {
                            break;
                        };
                        let pname = parent
                            .CurrentName()
                            .map(|b| b.display().to_string())
                            .unwrap_or_default();
                        if decides(&pname) {
                            let pkind = parent
                                .CurrentControlType()
                                .ok()
                                .and_then(|t| super::kind_name(t.0))
                                .unwrap_or("area");
                            return Some((pname, pkind));
                        }
                        cur = parent;
                    }
                }
            }
            Some((name, kind))
        }
    }

    /// The rectangle (left, top, right, bottom) of whatever is under a
    /// screen point, for outlining it.
    pub fn rect_at(x: i32, y: i32) -> Option<(i32, i32, i32, i32)> {
        physical_pixels();
        let uia = automation().ok()?;
        unsafe {
            let e = uia.ElementFromPoint(POINT { x, y }).ok()?;
            let r = e.CurrentBoundingRectangle().ok()?;
            (r.right > r.left && r.bottom > r.top).then_some((r.left, r.top, r.right, r.bottom))
        }
    }

    fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    mouseData: data as u32,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        }
    }

    /// A window's rectangle (left, top, right, bottom) in physical pixels.
    pub fn window_rect(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
        physical_pixels();
        let mut r = RECT::default();
        unsafe { GetWindowRect(HWND(hwnd as *mut _), &mut r).ok()? };
        (r.right > r.left && r.bottom > r.top).then_some((r.left, r.top, r.right, r.bottom))
    }

    /// Is Ctrl held down right now?
    pub fn ctrl_down() -> bool {
        unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000 != 0 }
    }

    /// Is a mouse button held down right now (a drag or a selection)?
    pub fn mouse_down() -> bool {
        unsafe {
            (GetAsyncKeyState(VK_LBUTTON.0 as i32) | GetAsyncKeyState(VK_RBUTTON.0 as i32)) as u16
                & 0x8000
                != 0
        }
    }

    /// Where the user's cursor is (physical pixels).
    pub fn cursor_pos() -> (i32, i32) {
        physical_pixels();
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        (p.x, p.y)
    }

    /// Press what is at a screen point the way assistive tools do, without
    /// the mouse: invoke a button or link, toggle a check box, select a tab
    /// or list item. Looks at the element and up to two parents (a label
    /// inside a button). False when nothing there can be pressed this way.
    pub fn press_at(x: i32, y: i32) -> bool {
        physical_pixels();
        let Ok(uia) = automation() else { return false };
        unsafe {
            let Ok(mut e) = uia.ElementFromPoint(POINT { x, y }) else {
                return false;
            };
            let walker = uia.ControlViewWalker().ok();
            for _ in 0..3 {
                if let Ok(p) =
                    e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                {
                    return p.Invoke().is_ok();
                }
                if let Ok(p) =
                    e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                {
                    return p.Toggle().is_ok();
                }
                if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                ) {
                    return p.Select().is_ok();
                }
                let Some(w) = &walker else { break };
                match w.GetParentElement(&e) {
                    Ok(parent) => e = parent,
                    Err(_) => break,
                }
            }
            false
        }
    }

    /// Give keyboard focus to the element at a point (a text box), without
    /// the mouse. False when it did not take focus.
    pub fn focus_at(x: i32, y: i32) -> bool {
        physical_pixels();
        let Ok(uia) = automation() else { return false };
        unsafe {
            let Ok(e) = uia.ElementFromPoint(POINT { x, y }) else {
                return false;
            };
            if e.SetFocus().is_err() {
                return false;
            }
            sleep(Duration::from_millis(60));
            e.CurrentHasKeyboardFocus().is_ok_and(|b| b.as_bool())
        }
    }

    /// Do something that needs the real cursor at a point (a click on a
    /// spot in a screenshot, scrolling), then put the user's cursor back
    /// where it was. It is away for well under a tenth of a second.
    pub fn at_point(x: i32, y: i32, act: impl FnOnce()) {
        physical_pixels();
        let _hands = crate::caption::Hands::new();
        unsafe {
            let mut home = POINT::default();
            let _ = GetCursorPos(&mut home);
            let _ = SetCursorPos(x, y);
            sleep(Duration::from_millis(15));
            act();
            sleep(Duration::from_millis(35));
            let _ = SetCursorPos(home.x, home.y);
        }
    }

    pub fn click(right: bool, double: bool) {
        let (down, up) = if right {
            (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
        } else {
            (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
        };
        let mut inputs = vec![mouse(down, 0), mouse(up, 0)];
        if double {
            inputs.extend([mouse(down, 0), mouse(up, 0)]);
        }
        unsafe {
            SendInput(&inputs, size_of::<INPUT>() as i32);
        }
    }

    /// Press the left button at one point, move to another and let go,
    /// then put the user's cursor back. A drag cannot be done without the
    /// real cursor; it is away for about a third of a second. The button
    /// is always released, whatever happens in between.
    pub fn drag(from: (i32, i32), to: (i32, i32)) {
        physical_pixels();
        let _hands = crate::caption::Hands::new();
        // Apps start a drag only once they see the mouse really move, so
        // each position is followed by a (zero) move event.
        let nudge = || unsafe {
            SendInput(&[mouse(MOUSEEVENTF_MOVE, 0)], size_of::<INPUT>() as i32);
        };
        unsafe {
            let mut home = POINT::default();
            let _ = GetCursorPos(&mut home);
            let _ = SetCursorPos(from.0, from.1);
            nudge();
            sleep(Duration::from_millis(30));
            SendInput(&[mouse(MOUSEEVENTF_LEFTDOWN, 0)], size_of::<INPUT>() as i32);
            sleep(Duration::from_millis(60));
            const STEPS: i32 = 12;
            for i in 1..=STEPS {
                let x = from.0 + (to.0 - from.0) * i / STEPS;
                let y = from.1 + (to.1 - from.1) * i / STEPS;
                let _ = SetCursorPos(x, y);
                nudge();
                sleep(Duration::from_millis(15));
            }
            sleep(Duration::from_millis(60));
            SendInput(&[mouse(MOUSEEVENTF_LEFTUP, 0)], size_of::<INPUT>() as i32);
            sleep(Duration::from_millis(35));
            let _ = SetCursorPos(home.x, home.y);
        }
    }

    /// Draw strokes with the real cursor, each one press of the left button,
    /// then put the user's cursor back. Checks `valid` all the way, and the
    /// button is let go whatever happens.
    pub fn draw(strokes: &[Vec<(i32, i32)>], valid: impl Fn() -> bool) -> Result<(), String> {
        struct Finish {
            home: POINT,
            pressed: bool,
        }
        impl Finish {
            fn release(&mut self) {
                if std::mem::take(&mut self.pressed) {
                    unsafe {
                        SendInput(&[mouse(MOUSEEVENTF_LEFTUP, 0)], size_of::<INPUT>() as i32);
                    }
                }
            }
        }
        impl Drop for Finish {
            fn drop(&mut self) {
                self.release();
                sleep(Duration::from_millis(20));
                unsafe {
                    let _ = SetCursorPos(self.home.x, self.home.y);
                }
            }
        }
        physical_pixels();
        let _hands = crate::caption::Hands::new();
        // Real movement events at screen positions, which the app gets every
        // one of. Moving with SetCursorPos lets Windows merge them: Paint
        // then saw only where a stroke began and ended.
        let (left, top, width, height) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
                GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
            )
        };
        let part = |at: i32, start: i32, size: i32| {
            // Rounded up, because Windows rounds down on the way back.
            ((i64::from(at - start) * 65536 + i64::from(size) - 1) / i64::from(size)) as i32
        };
        let go = |(x, y): (i32, i32)| {
            let mut input = mouse(
                MOUSEEVENTF_MOVE
                    | MOUSEEVENTF_ABSOLUTE
                    | MOUSEEVENTF_VIRTUALDESK
                    | MOUSEEVENTF_MOVE_NOCOALESCE,
                0,
            );
            unsafe {
                input.Anonymous.mi.dx = part(x, left, width);
                input.Anonymous.mi.dy = part(y, top, height);
                SendInput(&[input], size_of::<INPUT>() as i32);
            }
        };
        let mut finish = Finish {
            home: POINT::default(),
            pressed: false,
        };
        unsafe {
            let _ = GetCursorPos(&mut finish.home);
        }
        const STOPPED: &str = "Stopped before the drawing was finished.";
        for stroke in strokes {
            let Some(&first) = stroke.first() else {
                continue;
            };
            if !valid() {
                return Err(STOPPED.into());
            }
            go(first);
            sleep(Duration::from_millis(12));
            unsafe {
                SendInput(&[mouse(MOUSEEVENTF_LEFTDOWN, 0)], size_of::<INPUT>() as i32);
            }
            finish.pressed = true;
            sleep(Duration::from_millis(12));
            for pair in stroke.windows(2) {
                if !valid() {
                    return Err(STOPPED.into());
                }
                for p in crate::draw::between(pair[0], pair[1], 10.0) {
                    go(p);
                    sleep(Duration::from_millis(2));
                }
            }
            sleep(Duration::from_millis(12));
            finish.release();
            sleep(Duration::from_millis(12));
        }
        Ok(())
    }

    /// The name of the control with the keyboard focus.
    pub fn focused_name() -> String {
        let Ok(uia) = automation() else {
            return String::new();
        };
        unsafe {
            uia.GetFocusedElement()
                .and_then(|e| e.CurrentName())
                .map(|n| n.display().to_string())
                .unwrap_or_default()
        }
    }

    /// Scroll where the cursor is: positive `lines` goes down / right.
    pub fn scroll(lines: i32, horizontal: bool) {
        let input = if horizontal {
            mouse(MOUSEEVENTF_HWHEEL, lines * 120)
        } else {
            mouse(MOUSEEVENTF_WHEEL, -lines * 120)
        };
        unsafe {
            SendInput(&[input], size_of::<INPUT>() as i32);
        }
    }

    /// Every app in the Start menu, desktop and Store alike, as
    /// (name, "shell:AppsFolder\<id>") ready to open. Listing takes about a
    /// second, so the list is kept for ten minutes.
    pub fn start_apps() -> Vec<(String, std::path::PathBuf)> {
        use std::sync::{Mutex, OnceLock};
        use std::time::{Duration, Instant};
        type Cache = Mutex<Option<(Instant, Vec<(String, std::path::PathBuf)>)>>;
        static CACHE: OnceLock<Cache> = OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(None));
        if let Some((at, list)) = &*cache.lock().unwrap() {
            if at.elapsed() < Duration::from_secs(600) {
                return list.clone();
            }
        }
        let list = list_apps_folder().unwrap_or_default();
        *cache.lock().unwrap() = Some((Instant::now(), list.clone()));
        list
    }

    fn list_apps_folder() -> windows::core::Result<Vec<(String, std::path::PathBuf)>> {
        use windows::core::w;
        use windows::Win32::System::Com::{
            CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::UI::Shell::{
            BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName,
            SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
        };
        let mut out = Vec::new();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
            let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            loop {
                let mut one = [None];
                let mut got = 0u32;
                if items.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                    break;
                }
                let Some(item) = one[0].take() else { break };
                let (Ok(name), Ok(id)) = (
                    item.GetDisplayName(SIGDN_NORMALDISPLAY),
                    item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING),
                ) else {
                    continue;
                };
                if let (Ok(n), Ok(i)) = (name.to_string(), id.to_string()) {
                    out.push((
                        n,
                        std::path::PathBuf::from(format!("shell:AppsFolder\\{i}")),
                    ));
                }
                CoTaskMemFree(Some(name.0 as _));
                CoTaskMemFree(Some(id.0 as _));
            }
        }
        Ok(out)
    }

    /// Render the first pages of a PDF to PNG images with Windows' own PDF
    /// engine (no PDF library needed).
    pub fn pdf_pages(path: &str, max_pages: u32) -> Result<(u32, Vec<Vec<u8>>), String> {
        use windows::Data::Pdf::PdfDocument;
        use windows::Storage::StorageFile;
        use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
        let err = |e: windows::core::Error| format!("Could not read the PDF: {}", e.message());
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))
            .and_then(|op| op.join())
            .map_err(err)?;
        let doc = PdfDocument::LoadFromFileAsync(&file)
            .and_then(|op| op.join())
            .map_err(err)?;
        let count = doc.PageCount().map_err(err)?;
        let mut pages = Vec::new();
        for i in 0..count.min(max_pages) {
            let page = doc.GetPage(i).map_err(err)?;
            let stream = InMemoryRandomAccessStream::new().map_err(err)?;
            page.RenderToStreamAsync(&stream)
                .and_then(|op| op.join())
                .map_err(err)?;
            let size = stream.Size().map_err(err)? as u32;
            let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).map_err(err)?)
                .map_err(err)?;
            reader
                .LoadAsync(size)
                .and_then(|op| op.join())
                .map_err(err)?;
            let mut bytes = vec![0u8; size as usize];
            reader.ReadBytes(&mut bytes).map_err(err)?;
            pages.push(bytes);
            let _ = stream
                .cast::<windows::Foundation::IClosable>()
                .map(|c| c.Close());
        }
        Ok((count, pages))
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Element;
    pub fn list_elements(
        _window: isize,
        _query: &str,
        _limit: usize,
    ) -> Result<Vec<Element>, String> {
        Err("Reading the screen works on Windows only.".into())
    }
    pub fn teams_composer(
        _: isize,
        _: &str,
        _: bool,
        _: &str,
        _: impl Fn() -> Result<(), String>,
        _: impl Fn(),
    ) -> Result<String, String> {
        Err("Teams drafting requires Windows.".into())
    }
    pub fn focused_at(_x: i32, _y: i32) -> bool {
        false
    }
    pub fn element_at(_x: i32, _y: i32) -> Option<(String, &'static str)> {
        None
    }
    pub fn is_part_of(_x: i32, _y: i32, _name: &str, _kind: &str) -> bool {
        false
    }
    pub fn rect_at(_x: i32, _y: i32) -> Option<(i32, i32, i32, i32)> {
        None
    }
    pub fn cursor_pos() -> (i32, i32) {
        (0, 0)
    }
    pub fn ctrl_down() -> bool {
        false
    }
    pub fn mouse_down() -> bool {
        false
    }
    pub fn window_rect(_hwnd: isize) -> Option<(i32, i32, i32, i32)> {
        None
    }
    pub fn press_at(_x: i32, _y: i32) -> bool {
        false
    }
    pub fn focus_at(_x: i32, _y: i32) -> bool {
        false
    }
    pub fn at_point(_x: i32, _y: i32, act: impl FnOnce()) {
        act()
    }
    pub fn click(_right: bool, _double: bool) {}
    pub fn drag(_from: (i32, i32), _to: (i32, i32)) {}
    pub fn draw(_: &[Vec<(i32, i32)>], _: impl Fn() -> bool) -> Result<(), String> {
        Err("Drawing requires Windows.".into())
    }
    pub fn focused_name() -> String {
        String::new()
    }
    pub fn scroll(_lines: i32, _horizontal: bool) {}
    pub fn pdf_pages(_path: &str, _max_pages: u32) -> Result<(u32, Vec<Vec<u8>>), String> {
        Err("Reading PDFs works on Windows only.".into())
    }
    pub fn start_apps() -> Vec<(String, std::path::PathBuf)> {
        Vec::new()
    }
}

pub use imp::*;

#[cfg(test)]
mod tests {
    use super::*;

    /// By hand, with Paint in front: what the list says is there, and what
    /// is found under the same point.
    #[test]
    #[ignore]
    fn live_element_check() {
        let hwnd = crate::platform::list_windows()
            .into_iter()
            .find(|w| w.1.contains("Paint"))
            .expect("Paint")
            .0;
        crate::platform::focus_window(hwnd);
        std::thread::sleep(std::time::Duration::from_millis(500));
        for e in list_elements(hwnd, "", 80).unwrap() {
            let under = element_at(e.x, e.y);
            if under.as_ref() != Some(&(e.name.clone(), e.kind))
                && !is_part_of(e.x, e.y, &e.name, e.kind)
            {
                println!("{:?} {} at {},{}: {under:?}", e.name, e.kind, e.x, e.y);
            }
        }
    }

    /// Draws on whatever is at the given place, so it only runs by hand:
    /// open Paint in front, set AGENT_DESK_DRAW to "left,top" of an empty
    /// 500 x 350 pixel part of the canvas, and look at the result.
    #[test]
    #[ignore]
    fn live_draw() {
        let at = std::env::var("AGENT_DESK_DRAW").expect("left,top");
        let (x, y) = at.split_once(',').unwrap();
        let (x, y): (f64, f64) = (x.parse().unwrap(), y.parse().unwrap());
        let shapes = crate::draw::strokes(&serde_json::json!([
            {"ellipse": [x + 100.0, y + 100.0, 80, 80]},
            {"ellipse": [x + 70.0, y + 80.0, 8, 8]},
            {"ellipse": [x + 130.0, y + 80.0, 8, 8]},
            {"arc": [x + 100.0, y + 110.0, 40, 30, 0, 180]},
            {"rect": [x + 200.0, y + 20.0, x + 300.0, y + 180.0]},
            {"points": [[x + 320.0, y + 180.0], [x + 360.0, y + 20.0], [x + 400.0, y + 180.0]], "closed": true},
            {"points": [[x + 20.0, y + 260.0], [x + 120.0, y + 220.0], [x + 220.0, y + 300.0], [x + 320.0, y + 220.0], [x + 420.0, y + 280.0]], "smooth": true}
        ]))
        .unwrap();
        let shapes: Vec<Vec<(i32, i32)>> = shapes
            .iter()
            .map(|s| s.iter().map(|p| (p.0 as i32, p.1 as i32)).collect())
            .collect();
        let started = std::time::Instant::now();
        draw(&shapes, || true).unwrap();
        println!("drawn in {:?}", started.elapsed());
    }

    fn raw(ct: i32, name: &str, l: i32, t: i32) -> (i32, String, String, [i32; 4]) {
        (ct, name.into(), String::new(), [l, t, l + 40, t + 20])
    }

    #[test]
    fn only_useful_on_screen_elements_are_listed() {
        let list = shape(
            vec![
                raw(50000, "Send", 100, 100),
                raw(50000, "Send", 102, 101), // inner copy of the same button
                raw(50020, "Some text", 0, 0), // plain text: not clickable
                raw(50000, "", 10, 10),       // unnamed button
                raw(50004, "", 10, 50),       // unnamed text box: still useful
                raw(50000, "Minimize", -32000, -32000),
                raw(50005, "Learn more", 300, 300),
            ],
            "",
            50,
        );
        let names: Vec<(&str, &str)> = list.iter().map(|e| (e.kind, e.name.as_str())).collect();
        assert_eq!(
            names,
            [("button", "Send"), ("edit", ""), ("link", "Learn more")]
        );
        assert_eq!(list.iter().map(|e| e.id).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!((list[0].x, list[0].y), (120, 110));
    }

    #[test]
    fn query_and_limit() {
        let many: Vec<_> = (0..30)
            .map(|i| raw(50000, &format!("Item {i}"), i * 50, 0))
            .collect();
        assert_eq!(shape(many.clone(), "", 10).len(), 10);
        assert_eq!(
            shape(many, "item 2", 50)
                .iter()
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>(),
            [
                "Item 2", "Item 20", "Item 21", "Item 22", "Item 23", "Item 24", "Item 25",
                "Item 26", "Item 27", "Item 28", "Item 29"
            ]
        );
    }

    #[test]
    fn attach_labels() {
        assert!(is_attach_label("Attach files"));
        assert!(is_attach_label("Attach"));
        assert!(!is_attach_label("Send"));
        assert!(is_local_upload_label("Upload from this device"));
        assert!(is_local_upload_label("Upload from your computer"));
        assert!(!is_local_upload_label("Attach cloud files"));
        assert!(!is_local_upload_label("Browse cloud files"));
    }

    #[test]
    fn consequential_labels() {
        for yes in [
            "Upload",
            "Allow",
            "Authorize app",
            "Grant access",
            "I agree",
            "Yes",
            "OK",
            "Continue",
            "Commit changes",
            "Join meeting",
            "Call",
            "Update now",
        ] {
            assert!(is_consequential_label(yes), "{yes}");
        }
        for yes in [
            "Send",
            "Send now",
            "Delete conversation",
            "Place order",
            "Buy now",
            "Pay £20",
            "Submit",
            "Reply all",
            "Merge pull request",
            "Sign out",
            "Save",
        ] {
            assert!(is_consequential_label(yes), "{yes}");
        }
        for no in [
            "Attach files",
            "Type a message",
            "Learn more",
            "New tab",
            "Chat Kedhareswer Naidu (You)",
            "Search docs",
            "Sending tips",
            "Settings",
            "Settings",
        ] {
            assert!(!is_consequential_label(no), "{no}");
        }
    }
}
