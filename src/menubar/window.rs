//! The settings window: Apple's own controls, laid out in code. Like the menu,
//! it shows a `MenuState` and turns clicks into `Action`s, so the menu, the
//! window and the command line always agree. Main thread only.
use super::actions::{Action, DownloadStatus, JobStatus};
use super::model::MenuState;
use super::voices::{kokoro_label, kokoro_split, SYSTEM_DEFAULT};
use crate::config::{EngineKind, Speed};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::{NSArray, NSEdgeInsets, NSInteger, NSPoint, NSRect, NSSize, NSString};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Width of a pane, and of the grouped rows inside it.
const WIDTH: f64 = 600.0;
const MARGIN: f64 = 24.0;
const INNER: f64 = WIDTH - 2.0 * MARGIN;
/// How long a sample may take to start before Play is offered again.
const SAMPLE_START: Duration = Duration::from_secs(3);

type Handler = Rc<dyn Fn(&NSControl)>;
type Refresh = Box<dyn Fn(&MenuState)>;

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Target has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Vec<Handler>>]
    /// Receives every control's action. A control's tag says which handler.
    struct Target;

    impl Target {
        #[unsafe(method(fire:))]
        fn fire(&self, sender: &NSControl) {
            let handler = usize::try_from(sender.tag())
                .ok()
                .and_then(|i| self.ivars().borrow().get(i).cloned());
            if let Some(f) = handler {
                f(sender);
            }
        }
    }

    unsafe impl NSObjectProtocol for Target {}
);

impl Target {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RefCell::default());
        // SAFETY: plain NSObject init.
        unsafe { msg_send![super(this), init] }
    }
}

define_class!(
    // SAFETY: the overridden method calls super first, as documented.
    #[unsafe(super(NSTabViewController, NSViewController, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Vec<Retained<NSStackView>>>]
    /// One toolbar button per pane. The window takes the height of the pane.
    struct Panes;

    impl Panes {
        #[unsafe(method(tabView:didSelectTabViewItem:))]
        fn did_select(&self, tab_view: &NSTabView, item: Option<&NSTabViewItem>) {
            // SAFETY: same arguments, passed on.
            let _: () =
                unsafe { msg_send![super(self), tabView: tab_view, didSelectTabViewItem: item] };
            self.fit(true);
        }
    }

    unsafe impl NSObjectProtocol for Panes {}
);

impl Panes {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RefCell::default());
        // SAFETY: NSViewController's designated initializer accepts no nib.
        unsafe {
            msg_send![super(this), initWithNibName: None::<&NSString>, bundle: None::<&AnyObject>]
        }
    }

    fn add(&self, title: &str, symbol: &str, content: Retained<NSStackView>) {
        let mtm = self.mtm();
        let view = NSView::new(mtm);
        view.setFrameSize(NSSize::new(WIDTH, 100.0));
        view.addSubview(&content);
        for c in [
            content
                .topAnchor()
                .constraintEqualToAnchor(&view.topAnchor()),
            content
                .leadingAnchor()
                .constraintEqualToAnchor(&view.leadingAnchor()),
            content.widthAnchor().constraintEqualToConstant(WIDTH),
        ] {
            c.setActive(true);
        }
        let title = NSString::from_str(title);
        let pane = NSViewController::new(mtm);
        pane.setView(&view);
        pane.setTitle(Some(&title));
        let item = NSTabViewItem::tabViewItemWithViewController(&pane);
        item.setLabel(&title);
        item.setImage(symbol_image(symbol, &title).as_deref());
        self.ivars().borrow_mut().push(content);
        self.addTabViewItem(&item);
    }

    /// Give the window the height of the visible pane, keeping its top still.
    fn fit(&self, animate: bool) {
        let Some(window) = self.view().window() else {
            return;
        };
        let height = {
            let panes = self.ivars().borrow();
            let Some(pane) = usize::try_from(self.selectedTabViewItemIndex())
                .ok()
                .and_then(|i| panes.get(i))
            else {
                return;
            };
            pane.fittingSize().height
        };
        let content = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, height));
        let size = window.frameRectForContentRect(content).size;
        let old = window.frame();
        if (old.size.height - size.height).abs() < 0.5 && (old.size.width - size.width).abs() < 0.5
        {
            return;
        }
        let top = old.origin.y + old.size.height;
        let frame = NSRect::new(NSPoint::new(old.origin.x, top - size.height), size);
        let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        window.setFrame_display_animate(frame, true, animate && window.isVisible() && !still);
    }
}

fn symbol_image(name: &str, description: &NSString) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        Some(description),
    )
}

/// Builds rows and remembers how to refresh them.
struct Ui {
    mtm: MainThreadMarker,
    target: Retained<Target>,
    send: Rc<dyn Fn(Action)>,
    refresh: RefCell<Vec<Refresh>>,
}

impl Ui {
    /// Run `f` when the person uses `control`.
    fn on(&self, control: &NSControl, f: impl Fn(&NSControl) + 'static) {
        let mut handlers = self.target.ivars().borrow_mut();
        control.setTag(handlers.len() as NSInteger);
        handlers.push(Rc::new(f));
        // SAFETY: Target implements `fire:` and lives as long as the window.
        unsafe {
            control.setTarget(Some(&self.target));
            control.setAction(Some(sel!(fire:)));
        }
    }

    fn show(&self, f: impl Fn(&MenuState) + 'static) {
        self.refresh.borrow_mut().push(Box::new(f));
    }

    fn label(&self, text: &str) -> Retained<NSTextField> {
        let l = NSTextField::labelWithString(&NSString::from_str(text), self.mtm);
        l.setTranslatesAutoresizingMaskIntoConstraints(false);
        l
    }

    /// Smaller grey text that explains a row.
    fn note(&self, text: &str) -> Retained<NSTextField> {
        let l = NSTextField::wrappingLabelWithString(&NSString::from_str(text), self.mtm);
        l.setTranslatesAutoresizingMaskIntoConstraints(false);
        l.setSelectable(false);
        l.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        l.setTextColor(Some(&NSColor::secondaryLabelColor()));
        l.setPreferredMaxLayoutWidth(340.0);
        l
    }

    fn button(&self, title: &str) -> Retained<NSButton> {
        // SAFETY: no target or action yet; `on` sets both.
        let b = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                None,
                None,
                self.mtm,
            )
        };
        b.setTranslatesAutoresizingMaskIntoConstraints(false);
        b
    }

    fn stack(
        &self,
        orientation: NSUserInterfaceLayoutOrientation,
        spacing: f64,
    ) -> Retained<NSStackView> {
        let s = NSStackView::new(self.mtm);
        s.setTranslatesAutoresizingMaskIntoConstraints(false);
        s.setOrientation(orientation);
        s.setAlignment(
            if orientation == NSUserInterfaceLayoutOrientation::Vertical {
                NSLayoutAttribute::Leading
            } else {
                NSLayoutAttribute::CenterY
            },
        );
        s.setSpacing(spacing);
        s
    }

    fn column(&self, spacing: f64) -> Retained<NSStackView> {
        self.stack(NSUserInterfaceLayoutOrientation::Vertical, spacing)
    }

    /// `left` at the leading edge, `right` at the trailing one.
    fn row(&self, left: &NSView, right: Option<&NSView>) -> Retained<NSView> {
        let r = NSView::new(self.mtm);
        r.setTranslatesAutoresizingMaskIntoConstraints(false);
        r.addSubview(left);
        for c in [
            r.widthAnchor().constraintEqualToConstant(INNER),
            r.heightAnchor()
                .constraintGreaterThanOrEqualToConstant(40.0),
            left.leadingAnchor()
                .constraintEqualToAnchor_constant(&r.leadingAnchor(), 14.0),
            left.centerYAnchor()
                .constraintEqualToAnchor(&r.centerYAnchor()),
            left.topAnchor()
                .constraintGreaterThanOrEqualToAnchor_constant(&r.topAnchor(), 8.0),
        ] {
            c.setActive(true);
        }
        if let Some(right) = right {
            r.addSubview(right);
            for c in [
                right
                    .trailingAnchor()
                    .constraintEqualToAnchor_constant(&r.trailingAnchor(), -14.0),
                right
                    .centerYAnchor()
                    .constraintEqualToAnchor(&r.centerYAnchor()),
                right
                    .leadingAnchor()
                    .constraintGreaterThanOrEqualToAnchor_constant(&left.trailingAnchor(), 12.0),
            ] {
                c.setActive(true);
            }
        }
        r
    }

    /// A hairline between two rows.
    fn line(&self) -> Retained<NSView> {
        let holder = NSView::new(self.mtm);
        holder.setTranslatesAutoresizingMaskIntoConstraints(false);
        let line = NSBox::new(self.mtm);
        line.setBoxType(NSBoxType::Separator);
        line.setTranslatesAutoresizingMaskIntoConstraints(false);
        holder.addSubview(&line);
        for c in [
            holder.widthAnchor().constraintEqualToConstant(INNER),
            holder.heightAnchor().constraintEqualToConstant(1.0),
            line.heightAnchor().constraintEqualToConstant(1.0),
            line.topAnchor()
                .constraintEqualToAnchor(&holder.topAnchor()),
            line.leadingAnchor()
                .constraintEqualToAnchor_constant(&holder.leadingAnchor(), 14.0),
            line.trailingAnchor()
                .constraintEqualToAnchor_constant(&holder.trailingAnchor(), -14.0),
        ] {
            c.setActive(true);
        }
        holder
    }

    /// Put `content` on the rounded background that macOS uses for groups.
    fn group(&self, content: &NSView) -> Retained<NSView> {
        let holder = NSView::new(self.mtm);
        holder.setTranslatesAutoresizingMaskIntoConstraints(false);
        let back = NSBox::new(self.mtm);
        back.setTitlePosition(NSTitlePosition::NoTitle);
        back.setTranslatesAutoresizingMaskIntoConstraints(false);
        holder.addSubview(&back);
        holder.addSubview(content);
        let back: &NSView = &back;
        for v in [back, content] {
            for c in [
                v.topAnchor().constraintEqualToAnchor(&holder.topAnchor()),
                v.bottomAnchor()
                    .constraintEqualToAnchor(&holder.bottomAnchor()),
                v.leadingAnchor()
                    .constraintEqualToAnchor(&holder.leadingAnchor()),
                v.trailingAnchor()
                    .constraintEqualToAnchor(&holder.trailingAnchor()),
            ] {
                c.setActive(true);
            }
        }
        holder
    }

    fn rows(&self, rows: &[&NSView]) -> Retained<NSView> {
        let column = self.column(0.0);
        for (i, r) in rows.iter().enumerate() {
            if i > 0 {
                column.addArrangedSubview(&self.line());
            }
            column.addArrangedSubview(r);
        }
        self.group(&column)
    }

    fn pane(&self) -> Retained<NSStackView> {
        let p = self.column(10.0);
        p.setEdgeInsets(NSEdgeInsets {
            top: 20.0,
            left: MARGIN,
            bottom: MARGIN,
            right: MARGIN,
        });
        p
    }

    fn heading(&self, text: &str) -> Retained<NSTextField> {
        let l = self.label(text);
        l.setFont(Some(
            &NSFont::boldSystemFontOfSize(NSFont::systemFontSize()),
        ));
        l
    }

    /// A few choices side by side; `pick` says which one is on.
    fn choices(
        &self,
        name: &str,
        options: Vec<(&'static str, Action)>,
        pick: fn(&MenuState) -> usize,
    ) -> Retained<NSSegmentedControl> {
        let labels: Vec<_> = options.iter().map(|(l, _)| NSString::from_str(l)).collect();
        // SAFETY: no target or action yet; `on` sets both.
        let c = unsafe {
            NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                &NSArray::from_retained_slice(&labels),
                NSSegmentSwitchTracking::SelectOne,
                None,
                None,
                self.mtm,
            )
        };
        c.setTranslatesAutoresizingMaskIntoConstraints(false);
        c.setAccessibilityLabel(Some(&NSString::from_str(name)));
        let (send, me) = (self.send.clone(), c.clone());
        self.on(&c, move |_| {
            let i = usize::try_from(me.selectedSegment()).unwrap_or(0);
            if let Some((_, a)) = options.get(i) {
                send(a.clone());
            }
        });
        let me = c.clone();
        self.show(move |s| me.setSelectedSegment(pick(s) as NSInteger));
        c
    }
}

/// One voice in the list.
struct VoiceRow {
    engine: EngineKind,
    name: String,
    radio: Retained<NSButton>,
    play: Retained<NSButton>,
}

/// What the list of voices was built from.
#[derive(PartialEq, Clone)]
struct Voices {
    natural: Vec<String>,
    system: Vec<String>,
}

fn voice_pane(ui: &Rc<Ui>) -> Retained<NSStackView> {
    let pane = ui.pane();

    // The natural voices' download, or the helper they need.
    let title = ui.label("Natural voices");
    let detail = ui.note("");
    let words = ui.column(2.0);
    words.addArrangedSubview(&title);
    words.addArrangedSubview(&detail);
    let get = ui.button("Download");
    let bar = NSProgressIndicator::new(ui.mtm);
    bar.setTranslatesAutoresizingMaskIntoConstraints(false);
    bar.setIndeterminate(false);
    bar.setMaxValue(100.0);
    bar.widthAnchor()
        .constraintEqualToConstant(150.0)
        .setActive(true);
    let right = ui.stack(NSUserInterfaceLayoutOrientation::Horizontal, 8.0);
    right.addArrangedSubview(&bar);
    right.addArrangedSubview(&get);
    let offer = ui.group(&ui.row(&words, Some(&right)));
    let wanted = Rc::new(Cell::new(false)); // true: espeak-ng, false: the voices
    let (send, w) = (ui.send.clone(), wanted.clone());
    ui.on(&get, move |_| {
        send(if w.get() {
            Action::InstallEspeak
        } else {
            Action::DownloadKokoro
        });
    });
    pane.addArrangedSubview(&offer);
    ui.show({
        let offer = offer.clone();
        move |s| {
            let helper = s.model_installed && s.espeak_missing;
            wanted.set(helper);
            offer.setHidden(s.model_installed && !helper);
            let (text, action, percent) = offer_words(s, helper);
            detail.setStringValue(&NSString::from_str(&text));
            get.setHidden(action.is_none());
            if let Some(a) = action {
                get.setTitle(&NSString::from_str(a));
            }
            bar.setHidden(percent.is_none());
            bar.setDoubleValue(f64::from(percent.unwrap_or(0)));
        }
    });

    let (list, scroll) = voice_scroller(ui);
    pane.addArrangedSubview(&ui.group(&scroll));
    let rows: Rc<RefCell<Vec<VoiceRow>>> = Rc::default();
    let built: RefCell<Option<Voices>> = RefCell::new(None);
    let playing: Rc<RefCell<Option<(String, Instant)>>> = Rc::default();
    let this = Rc::downgrade(ui);
    ui.show(move |s| {
        let (mut natural, rest) = kokoro_split(&s.kokoro_voices);
        natural.extend(rest);
        let want = Voices {
            natural,
            system: s.say_voices.clone(),
        };
        if built.borrow().as_ref() != Some(&want) {
            if let Some(ui) = this.upgrade() {
                fill_voices(&ui, &list, &want, &rows, &playing);
            }
            built.replace(Some(want));
        }
        // A sample that ended, or never began, can be played again.
        if !s.speaking {
            let mut p = playing.borrow_mut();
            if p.as_ref()
                .is_some_and(|(_, at)| at.elapsed() > SAMPLE_START)
            {
                *p = None;
            }
        }
        show_voices(s, &rows.borrow(), playing.borrow().as_ref());
    });

    let speed = ui.choices(
        "Speed",
        vec![
            ("Slow", Action::SetSpeed(Speed::Slow)),
            ("Normal", Action::SetSpeed(Speed::Normal)),
            ("Fast", Action::SetSpeed(Speed::Fast)),
            ("Faster", Action::SetSpeed(Speed::Faster)),
        ],
        |s| match s.speed {
            Speed::Slow => 0,
            Speed::Normal => 1,
            Speed::Fast => 2,
            Speed::Faster => 3,
        },
    );
    pane.addArrangedSubview(&ui.rows(&[&*ui.row(&ui.label("Speed"), Some(&speed))]));
    pane
}

/// What the offer above the list says: its text, its button and its progress.
fn offer_words(s: &MenuState, helper: bool) -> (String, Option<&'static str>, Option<u8>) {
    if helper {
        return match &s.espeak_job {
            JobStatus::Running => ("Installing espeak-ng\u{2026}".into(), None, None),
            JobStatus::Failed(why) => (
                format!("espeak-ng was not installed: {why}"),
                Some("Try Again"),
                None,
            ),
            JobStatus::Idle => (
                "They need a small helper called espeak-ng. Until then, the system voice is used."
                    .into(),
                Some("Install"),
                None,
            ),
        };
    }
    match &s.download {
        DownloadStatus::Running(p) => (format!("Downloading\u{2026} {p}%"), None, Some(*p)),
        DownloadStatus::Failed(why) => (
            format!("The download stopped: {why}"),
            Some("Try Again"),
            None,
        ),
        DownloadStatus::Idle => (
            "They sound much more like a person. A one-time download of 350 MB.".into(),
            Some("Download"),
            None,
        ),
    }
}

/// An empty list that scrolls, and the scroll view around it.
fn voice_scroller(ui: &Ui) -> (Retained<NSStackView>, Retained<NSScrollView>) {
    let list = ui.column(0.0);
    let scroll = NSScrollView::new(ui.mtm);
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDocumentView(Some(&list));
    let clip = scroll.contentView();
    for c in [
        scroll.widthAnchor().constraintEqualToConstant(INNER),
        scroll.heightAnchor().constraintEqualToConstant(268.0),
        list.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
        list.leadingAnchor()
            .constraintEqualToAnchor(&clip.leadingAnchor()),
        list.widthAnchor().constraintEqualToConstant(INNER),
    ] {
        c.setActive(true);
    }
    (list, scroll)
}

fn fill_voices(
    ui: &Ui,
    list: &NSStackView,
    voices: &Voices,
    rows: &Rc<RefCell<Vec<VoiceRow>>>,
    playing: &Rc<RefCell<Option<(String, Instant)>>>,
) {
    for v in list.arrangedSubviews().iter() {
        v.removeFromSuperview();
    }
    rows.borrow_mut().clear();
    for (title, engine, names) in [
        ("Natural voices", EngineKind::Kokoro, &voices.natural),
        ("System voices", EngineKind::Say, &voices.system),
    ] {
        if names.is_empty() {
            continue;
        }
        let h = ui.label(title);
        h.setFont(Some(&NSFont::boldSystemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        h.setTextColor(Some(&NSColor::secondaryLabelColor()));
        list.addArrangedSubview(&ui.row(&h, None));
        for name in names {
            list.addArrangedSubview(&ui.line());
            let row = voice_row(ui, engine, name, rows, playing);
            list.addArrangedSubview(&row);
        }
    }
}

fn voice_row(
    ui: &Ui,
    engine: EngineKind,
    name: &str,
    rows: &Rc<RefCell<Vec<VoiceRow>>>,
    playing: &Rc<RefCell<Option<(String, Instant)>>>,
) -> Retained<NSView> {
    // "Heart (American Woman)": the second part is shown in grey.
    let label = if engine == EngineKind::Kokoro {
        kokoro_label(name)
    } else {
        name.to_string()
    };
    let (title, kind) = match label.split_once(" (") {
        Some((a, b)) if engine == EngineKind::Kokoro => (a, b.trim_end_matches(')')),
        _ => (label.as_str(), ""),
    };
    // SAFETY: no target or action yet; `on` sets both.
    let radio = unsafe {
        NSButton::radioButtonWithTitle_target_action(&NSString::from_str(title), None, None, ui.mtm)
    };
    radio.setTranslatesAutoresizingMaskIntoConstraints(false);
    radio.setAccessibilityLabel(Some(&NSString::from_str(&label)));
    let (send, voice, all) = (ui.send.clone(), name.to_string(), Rc::downgrade(rows));
    ui.on(&radio, move |_| {
        // Each radio button has its own row, so AppKit can't group them.
        if let Some(rows) = all.upgrade() {
            for r in rows.borrow().iter() {
                r.radio
                    .setState(state(r.engine == engine && r.name == voice));
            }
        }
        send(Action::SetVoice(engine, voice.clone()));
    });
    let left = ui.stack(NSUserInterfaceLayoutOrientation::Horizontal, 8.0);
    left.addArrangedSubview(&radio);
    if !kind.is_empty() {
        let k = ui.label(kind);
        k.setTextColor(Some(&NSColor::secondaryLabelColor()));
        left.addArrangedSubview(&k);
    }
    let play = ui.button("Play");
    play.setControlSize(NSControlSize::Small);
    play.setFont(Some(&NSFont::systemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    play.widthAnchor()
        .constraintEqualToConstant(56.0)
        .setActive(true);
    let (send, voice, playing, all) = (
        ui.send.clone(),
        name.to_string(),
        playing.clone(),
        Rc::downgrade(rows),
    );
    ui.on(&play, move |_| {
        let was = playing.take().is_some_and(|(v, _)| v == voice);
        if was {
            send(Action::StopReading);
        } else {
            playing.replace(Some((voice.clone(), Instant::now())));
            send(Action::PlayVoice(voice.clone()));
        }
        if let Some(rows) = all.upgrade() {
            show_play(&rows.borrow(), playing.borrow().as_ref());
        }
    });
    rows.borrow_mut().push(VoiceRow {
        engine,
        name: name.to_string(),
        radio,
        play: play.clone(),
    });
    ui.row(&left, Some(&play))
}

fn state(on: bool) -> NSControlStateValue {
    if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    }
}

fn show_voices(s: &MenuState, rows: &[VoiceRow], playing: Option<&(String, Instant)>) {
    let engine = s.speaking_engine();
    let voice = match engine {
        EngineKind::Kokoro => s.kokoro_voice.as_str(),
        EngineKind::Say => s.say_voice.as_deref().unwrap_or(SYSTEM_DEFAULT),
    };
    for r in rows {
        r.radio
            .setState(state(r.engine == engine && r.name == voice));
    }
    show_play(rows, playing);
}

fn show_play(rows: &[VoiceRow], playing: Option<&(String, Instant)>) {
    for r in rows {
        let on = playing.is_some_and(|(v, _)| *v == r.name);
        let label = kokoro_label(&r.name);
        let (title, what) = if on {
            ("Stop", format!("Stop the sample of {label}"))
        } else {
            ("Play", format!("Play a sample of {label}"))
        };
        r.play.setTitle(&NSString::from_str(title));
        r.play
            .setAccessibilityLabel(Some(&NSString::from_str(&what)));
    }
}

/// The window. Closing it only hides it, so it reopens on the same pane.
pub struct SettingsWindow {
    window: Retained<NSWindow>,
    panes: Retained<Panes>,
    ui: Rc<Ui>,
}

impl SettingsWindow {
    /// `None` off the main thread. `send` runs an action in the background.
    pub fn new(send: Rc<dyn Fn(Action)>, s: &MenuState) -> Option<SettingsWindow> {
        let mtm = MainThreadMarker::new()?;
        let ui = Rc::new(Ui {
            mtm,
            target: Target::new(mtm),
            send,
            refresh: RefCell::default(),
        });
        let panes = Panes::new(mtm);
        panes.setTabStyle(NSTabViewControllerTabStyle::Toolbar);
        panes.add("Voice", "waveform", voice_pane(&ui));

        let window = NSWindow::windowWithContentViewController(&panes);
        // No minimise or zoom button: Apple's advice for settings windows.
        window.setStyleMask(NSWindowStyleMask::Titled | NSWindowStyleMask::Closable);
        window.setToolbarStyle(NSWindowToolbarStyle::Preference);
        // SAFETY: we own the window, so closing must not release it.
        unsafe { window.setReleasedWhenClosed(false) };
        let this = SettingsWindow { window, panes, ui };
        this.update(s);
        this.panes.fit(false);
        this.window.center();
        Some(this)
    }

    /// Show the state the controls stand for.
    pub fn update(&self, s: &MenuState) {
        for f in self.ui.refresh.borrow().iter() {
            f(s);
        }
        self.panes.fit(true);
    }

    /// Bring the window in front of other apps, which a menu-bar app must ask for.
    pub fn open(&self, s: &MenuState) {
        self.update(s);
        let app = NSApplication::sharedApplication(self.ui.mtm);
        #[allow(deprecated)] // `activate` leaves a menu-bar app's windows behind.
        app.activateIgnoringOtherApps(true);
        self.window.makeKeyAndOrderFront(None);
    }
}
