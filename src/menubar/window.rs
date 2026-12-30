//! The settings window: Apple's own controls, laid out in code. Like the menu,
//! it shows a `MenuState` and turns clicks into `Action`s, so the menu, the
//! window and the command line always agree. Main thread only.
use super::actions::{Action, Health, TITLE};
use super::icon;
use super::model::{Connection, MenuState};
use super::panes::{self, Offer};
use super::voices::{kokoro_label, kokoro_split, SYSTEM_DEFAULT};
use crate::config::{EngineKind, ReadMode, Speed};
use crate::shortcuts::{self, Shortcuts};
use crate::upgrade::this_install;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{
    define_class, msg_send, sel, AnyThread, ClassType, DefinedClass, MainThreadMarker,
    MainThreadOnly,
};
use objc2_app_kit::*;
use objc2_foundation::{
    NSArray, NSDate, NSDateFormatter, NSDateFormatterStyle, NSEdgeInsets, NSInteger, NSPoint,
    NSRect, NSSize, NSString, NSURL,
};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Width of a pane, and of the grouped rows inside it.
const WIDTH: f64 = 600.0;
const MARGIN: f64 = 24.0;
const INNER: f64 = WIDTH - 2.0 * MARGIN;
/// How long a sample may take to start before Play is offered again.
const SAMPLE_START: Duration = Duration::from_secs(3);
/// The longest summary the window offers.
const MAX_SENTENCES: u8 = 20;
/// Key codes that don't name a shortcut.
const ESCAPE: u16 = 53;
const DELETE: u16 = 51;
const FORWARD_DELETE: u16 = 117;

type Handler = Rc<dyn Fn(&NSControl)>;
type Refresh = Box<dyn Fn(&MenuState)>;
type Heard = Rc<dyn Fn(Press)>;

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

define_class!(
    // SAFETY: the overridden method calls super, as documented.
    #[unsafe(super(NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    /// Stops waiting for new keys when the person turns to something else.
    struct Window;

    impl Window {
        #[unsafe(method(resignKeyWindow))]
        fn resign_key(&self) {
            self.makeFirstResponder(None);
            // SAFETY: no arguments.
            let _: () = unsafe { msg_send![super(self), resignKeyWindow] };
        }
    }

    unsafe impl NSObjectProtocol for Window {}
);

/// What was pressed while a shortcut was being recorded.
enum Press {
    /// In the form `shortcuts::parse` takes.
    Keys(String),
    Clear,
    Cancel,
}

#[derive(Default)]
struct RecorderState {
    on: Cell<bool>,
    heard: RefCell<Option<Heard>>,
}

define_class!(
    // SAFETY: the overridden methods call super for what they don't take.
    #[unsafe(super(NSButton, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RecorderState]
    /// A button that takes the next keys pressed as a shortcut.
    struct Recorder;

    impl Recorder {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            // SAFETY: no arguments.
            self.ivars().on.get() || unsafe { msg_send![super(self), acceptsFirstResponder] }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if !self.hear(event) {
                // SAFETY: same argument, passed on.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        // Combinations with Command arrive here instead.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            // SAFETY: same argument, passed on.
            self.hear(event) || unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            if self.ivars().on.get() {
                self.tell(Press::Cancel);
            }
            // SAFETY: no arguments.
            unsafe { msg_send![super(self), resignFirstResponder] }
        }
    }

    unsafe impl NSObjectProtocol for Recorder {}
);

impl Recorder {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RecorderState::default());
        let zero = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
        // SAFETY: NSView's designated initializer.
        unsafe { msg_send![super(this), initWithFrame: zero] }
    }

    fn tell(&self, press: Press) {
        let heard = self.ivars().heard.borrow().clone();
        if let Some(f) = heard {
            f(press);
        }
    }

    /// Returns whether the keys were for us.
    fn hear(&self, event: &NSEvent) -> bool {
        if !self.ivars().on.get() {
            return false;
        }
        let flags = event.modifierFlags();
        let mut keys: Vec<&str> = [
            (NSEventModifierFlags::Control, "ctrl"),
            (NSEventModifierFlags::Option, "alt"),
            (NSEventModifierFlags::Shift, "shift"),
            (NSEventModifierFlags::Command, "cmd"),
        ]
        .iter()
        .filter(|(f, _)| flags.contains(*f))
        .map(|(_, name)| *name)
        .collect();
        let press = match event.keyCode() {
            ESCAPE => Press::Cancel,
            DELETE | FORWARD_DELETE if keys.is_empty() => Press::Clear,
            code => {
                keys.push(shortcuts::key_name(code).unwrap_or("?"));
                Press::Keys(keys.join("+"))
            }
        };
        self.tell(press);
        true
    }
}

fn symbol_image(name: &str, description: &NSString) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        Some(description),
    )
}

/// The app's own picture, `points` wide, sharp on a Retina screen.
fn app_image(points: u32) -> Option<Retained<NSImage>> {
    let pixels = points * 2;
    let rgba = icon::tile_rgba(pixels);
    // SAFETY: with no planes given, AppKit allocates the bitmap itself, with
    // the rows as long as asked for: `rgba` fills it exactly.
    let rep = unsafe {
        let rep = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            pixels as NSInteger,
            pixels as NSInteger,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            NSBitmapFormat::AlphaNonpremultiplied,
            pixels as NSInteger * 4,
            32,
        )?;
        let to = rep.bitmapData();
        if to.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(rgba.as_ptr(), to, rgba.len());
        rep
    };
    let size = NSSize::new(f64::from(points), f64::from(points));
    rep.setSize(size);
    let image = NSImage::initWithSize(NSImage::alloc(), size);
    image.addRepresentation(&rep);
    Some(image)
}

/// Builds rows and remembers how to refresh them.
struct Ui {
    mtm: MainThreadMarker,
    target: Retained<Target>,
    send: Rc<dyn Fn(Action)>,
    /// Told when a shortcut is being recorded, and when that is over.
    recording: Rc<dyn Fn(bool)>,
    home: PathBuf,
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
        l.setPreferredMaxLayoutWidth(370.0);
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

    /// Add `row` to `column`, as wide as the column.
    fn add_row(&self, column: &NSStackView, row: &NSView) {
        column.addArrangedSubview(row);
        row.widthAnchor()
            .constraintEqualToAnchor(&column.widthAnchor())
            .setActive(true);
    }

    fn rows(&self, rows: &[&NSView]) -> Retained<NSView> {
        let column = self.column(0.0);
        column
            .widthAnchor()
            .constraintEqualToConstant(INNER)
            .setActive(true);
        for (i, r) in rows.iter().enumerate() {
            if i > 0 {
                self.add_row(&column, &self.line());
            }
            self.add_row(&column, r);
        }
        self.group(&column)
    }

    /// A row's title with an explanation under it.
    fn titled(&self, title: &NSView, note: &NSView) -> Retained<NSStackView> {
        let words = self.column(2.0);
        words.addArrangedSubview(title);
        words.addArrangedSubview(note);
        words
    }

    /// A row with a switch; `get` says whether it is on.
    fn switch(
        &self,
        name: &str,
        note: &str,
        get: fn(&MenuState) -> bool,
        set: fn(bool) -> Action,
    ) -> Retained<NSView> {
        let c = NSSwitch::new(self.mtm);
        c.setTranslatesAutoresizingMaskIntoConstraints(false);
        c.setAccessibilityLabel(Some(&NSString::from_str(name)));
        let (send, me) = (self.send.clone(), c.clone());
        self.on(&c, move |_| {
            send(set(me.state() == NSControlStateValueOn));
        });
        let me = c.clone();
        self.show(move |s| {
            // Setting the same state again would cut its animation short.
            if me.state() != state(get(s)) {
                me.setState(state(get(s)));
            }
        });
        self.row(&self.titled(&self.label(name), &self.note(note)), Some(&c))
    }

    /// Text and a button that both follow an `Offer`.
    fn follow(
        &self,
        note: &Retained<NSTextField>,
        button: &Retained<NSButton>,
        get: fn(&MenuState) -> Option<Offer>,
    ) {
        let next: Rc<RefCell<Option<Action>>> = Rc::default();
        let (send, n) = (self.send.clone(), next.clone());
        self.on(button, move |b| {
            let action = n.take();
            if let Some(a) = action {
                b.setEnabled(false); // until the next state says otherwise
                send(a);
            }
        });
        let (note, button) = (note.clone(), button.clone());
        self.show(move |s| {
            let Some(o) = get(s) else { return };
            note.setStringValue(&NSString::from_str(&o.text));
            button.setHidden(o.button.is_none());
            button.setEnabled(true);
            if let Some((title, _)) = &o.button {
                button.setTitle(&NSString::from_str(title));
            }
            next.replace(o.button.map(|(_, a)| a));
        });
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

    /// A titled group of rows, set apart from what is above it.
    fn section(&self, pane: &NSStackView, title: &str, rows: &[&NSView]) {
        if let Some(above) = pane.arrangedSubviews().lastObject() {
            pane.setCustomSpacing_afterView(20.0, &above);
        }
        pane.addArrangedSubview(&self.heading(title));
        pane.addArrangedSubview(&self.rows(rows));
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

fn voice_pane(ui: &Rc<Ui>, rows: &Rc<RefCell<Vec<VoiceRow>>>) -> Retained<NSStackView> {
    let pane = ui.pane();

    // The helper of the natural voices, always, and then their download.
    let (state, fix) = (ui.note(""), ui.button("Install"));
    pane.addArrangedSubview(
        &ui.rows(&[&*ui.row(&ui.titled(&ui.label("espeak-ng"), &state), Some(&fix))]),
    );
    ui.follow(&state, &fix, |s| Some(panes::helper(s, when)));
    let note = ui.note("");
    let words = ui.titled(&ui.label("Natural voices"), &note);
    let get = ui.button("Download");
    let bar = NSProgressIndicator::new(ui.mtm);
    bar.setTranslatesAutoresizingMaskIntoConstraints(false);
    bar.setIndeterminate(false);
    bar.setMaxValue(100.0);
    bar.widthAnchor()
        .constraintEqualToConstant(120.0)
        .setActive(true);
    let right = ui.stack(NSUserInterfaceLayoutOrientation::Horizontal, 8.0);
    right.addArrangedSubview(&bar);
    right.addArrangedSubview(&get);
    let offer = ui.rows(&[&*ui.row(&words, Some(&right))]);
    pane.addArrangedSubview(&offer);
    ui.follow(&note, &get, panes::natural_voices);
    ui.show(move |s| {
        let o = panes::natural_voices(s);
        offer.setHidden(o.is_none());
        let percent = o.and_then(|o| o.percent);
        bar.setHidden(percent.is_none());
        bar.setDoubleValue(f64::from(percent.unwrap_or(0)));
    });

    let (list, scroll) = voice_scroller(ui);
    pane.addArrangedSubview(&ui.group(&scroll));
    let rows = rows.clone();
    let built: RefCell<Option<Voices>> = RefCell::new(None);
    let playing: Rc<RefCell<Option<(String, Instant)>>> = Rc::default();
    let this = Rc::downgrade(ui);
    ui.show(move |s| {
        // Voices that can't speak aren't offered.
        let mut natural = Vec::new();
        if !s.espeak_missing {
            let (front, rest) = kokoro_split(&s.kokoro_voices);
            natural = [front, rest].concat();
        }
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
        list.widthAnchor()
            .constraintEqualToAnchor(&clip.widthAnchor()),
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
        ui.add_row(list, &ui.row(&h, None));
        for name in names {
            ui.add_row(list, &ui.line());
            ui.add_row(list, &voice_row(ui, engine, name, rows, playing));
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
    let label = kokoro_label(name);
    // The second part of the name is shown in grey.
    let (title, kind) = panes::name_and_kind(&label);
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

/// Scroll the list to the chosen voice.
fn show_chosen(rows: &[VoiceRow]) {
    let chosen = rows
        .iter()
        .find(|r| r.radio.state() == NSControlStateValueOn);
    if let Some(r) = chosen {
        // SAFETY: the radio button is in the list, which outlives this call.
        if let Some(row) = unsafe { r.radio.superview().and_then(|v| v.superview()) } {
            row.scrollRectToVisible(row.bounds());
        }
    }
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

fn general_pane(ui: &Rc<Ui>) -> Retained<NSStackView> {
    let pane = ui.pane();
    let welcome = welcome(ui);
    pane.addArrangedSubview(&welcome);
    pane.addArrangedSubview(&ui.rows(&[&*ui.switch(
        "Open at Login",
        "Replies are read aloud even when the menu bar icon is closed.",
        |s| s.login_enabled,
        |_| Action::ToggleLoginItem,
    )]));

    let (title, note) = (ui.label(""), ui.note(""));
    let connect = ui.button("Connect");
    let (check_note, check) = (ui.note(""), ui.button("Check Now"));
    ui.section(
        &pane,
        "Claude Code",
        &[
            &*ui.row(&ui.titled(&title, &note), Some(&connect)),
            &*ui.row(
                &ui.titled(&ui.label("Health check"), &check_note),
                Some(&check),
            ),
        ],
    );
    ui.follow(&note, &connect, |s| Some(panes::connection(s, when).1));
    ui.show(move |s| {
        title.setStringValue(&NSString::from_str(panes::connection(s, when).0));
        // Return's button is the coloured one: the thing to do first.
        let new = matches!(s.connection, Connection::None | Connection::OldName);
        connect.setKeyEquivalent(&NSString::from_str(if new { "\r" } else { "" }));
        welcome.setHidden(!new);
    });
    ui.follow(&check_note, &check, |s| Some(panes::health(s)));
    let tick = symbol_image("checkmark", &NSString::from_str("Passed"));
    ui.show(move |s| {
        let good = s.health == Health::Good;
        check.setImage(if good { tick.as_deref() } else { None });
        check.setImagePosition(if good {
            NSCellImagePosition::ImageLeading
        } else {
            NSCellImagePosition::NoImage
        });
    });

    // The voice they chose can't speak yet: the same offer as under Voice.
    let (why, get) = (ui.note(""), ui.button("Install"));
    let missing = ui.rows(&[&*ui.row(
        &ui.titled(&ui.label("Your natural voice isn't ready"), &why),
        Some(&get),
    )]);
    pane.addArrangedSubview(&missing);
    ui.follow(&why, &get, |s| {
        if s.espeak_missing {
            Some(panes::helper(s, when))
        } else {
            panes::natural_voices(s)
        }
    });
    ui.show(move |s| missing.setHidden(!panes::stand_in(s)));

    let remove = ui.button("Uninstall\u{2026}");
    let (send, mtm) = (ui.send.clone(), ui.mtm);
    ui.on(&remove, move |_| {
        if confirm_uninstall(mtm) {
            send(Action::Uninstall);
        }
    });
    ui.section(
        &pane,
        "Remove",
        &[&*ui.row(
            &ui.titled(
                &ui.label("Disconnect and remove settings"),
                &ui.note("Your other Claude Code settings are left alone."),
            ),
            Some(&remove),
        )],
    );
    pane
}

/// A time the way this Mac writes it, such as `Today at 10:32 AM`.
fn when(at: u64) -> String {
    let f = NSDateFormatter::new();
    f.setDateStyle(NSDateFormatterStyle::MediumStyle);
    f.setTimeStyle(NSDateFormatterStyle::ShortStyle);
    f.setDoesRelativeDateFormatting(true);
    f.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(at as f64))
        .to_string()
}

/// What to do first, shown until Claude Code is connected.
fn welcome(ui: &Ui) -> Retained<NSStackView> {
    let row = ui.stack(NSUserInterfaceLayoutOrientation::Horizontal, 14.0);
    if let Some(image) = app_image(56) {
        let icon = NSImageView::imageViewWithImage(&image, ui.mtm);
        icon.setTranslatesAutoresizingMaskIntoConstraints(false);
        row.addArrangedSubview(&icon);
    }
    let title = ui.label(&format!("Welcome to {TITLE}"));
    title.setFont(Some(&NSFont::boldSystemFontOfSize(17.0)));
    row.addArrangedSubview(&ui.titled(
        &title,
        &ui.note(&format!(
            "{}\nTwo steps: connect Claude Code below, then choose a voice under Voice.",
            crate::SAID
        )),
    ));
    row
}

fn confirm_uninstall(mtm: MainThreadMarker) -> bool {
    let text = format!(
        "Claude Code stops reading replies aloud, the settings are removed, and the app quits. Saved transcripts and downloaded voices stay.\n\nTo remove the program as well, {} afterwards.",
        panes::installed_with(&this_install()).1
    );
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(&format!("Uninstall {TITLE}?")));
    alert.setInformativeText(&NSString::from_str(&text));
    let yes = alert.addButtonWithTitle(&NSString::from_str("Uninstall"));
    yes.setHasDestructiveAction(true);
    yes.setKeyEquivalent(&NSString::from_str("")); // Return must not remove anything
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    alert.runModal() == NSAlertFirstButtonReturn
}

fn reading_pane(ui: &Rc<Ui>) -> Retained<NSStackView> {
    let pane = ui.pane();
    let mode = ui.choices(
        "Read aloud",
        vec![
            ("Final Answer", Action::SetReadMode(ReadMode::FinalAnswer)),
            ("Everything", Action::SetReadMode(ReadMode::Everything)),
            ("Short Summary", Action::SetReadMode(ReadMode::Summary)),
        ],
        |s| match s.read_mode {
            ReadMode::FinalAnswer => 0,
            ReadMode::Everything => 1,
            ReadMode::Summary => 2,
        },
    );

    let count = ui.label("");
    let step = NSStepper::new(ui.mtm);
    step.setTranslatesAutoresizingMaskIntoConstraints(false);
    step.setAccessibilityLabel(Some(&NSString::from_str("Summary length")));
    step.setMinValue(1.0);
    step.setMaxValue(f64::from(MAX_SENTENCES));
    step.setValueWraps(false);
    let (send, me, shown) = (ui.send.clone(), step.clone(), count.clone());
    ui.on(&step, move |_| {
        let n = u8::try_from(me.integerValue()).unwrap_or(1).max(1);
        shown.setStringValue(&NSString::from_str(&panes::sentences(n)));
        send(Action::Set("summary_sentences", n.to_string()));
    });
    let length = ui.stack(NSUserInterfaceLayoutOrientation::Horizontal, 6.0);
    length.addArrangedSubview(&count);
    length.addArrangedSubview(&step);
    ui.show(move |s| {
        let on = s.read_mode == ReadMode::Summary;
        // The terminal takes longer ones, which must not be cut down here.
        step.setMaxValue(f64::from(s.summary_sentences.max(MAX_SENTENCES)));
        step.setIntegerValue(NSInteger::from(s.summary_sentences));
        step.setEnabled(on);
        count.setStringValue(&NSString::from_str(&panes::sentences(s.summary_sentences)));
        let ink = if on {
            NSColor::labelColor()
        } else {
            NSColor::disabledControlTextColor()
        };
        count.setTextColor(Some(&ink));
    });
    pane.addArrangedSubview(&ui.rows(&[
        &*ui.row(&ui.label("Read aloud"), Some(&mode)),
        &*ui.row(
            &ui.titled(
                &ui.label("Summary length"),
                &ui.note("Used by Short Summary."),
            ),
            Some(&length),
        ),
        &*ui.switch(
            "Say when code is skipped",
            "A short \u{201C}code block skipped\u{201D} in place of the code.",
            |s| s.code_notice,
            |on| Action::Set("code_notice", on.to_string()),
        ),
    ]));

    let place = ui.note("");
    let choose = ui.button("Choose\u{2026}");
    let dir: Rc<RefCell<PathBuf>> = Rc::default();
    let (send, mtm, from) = (ui.send.clone(), ui.mtm, dir.clone());
    ui.on(&choose, move |_| {
        let start = from.borrow().clone();
        if let Some(chosen) = choose_folder(mtm, &start) {
            send(Action::Set("archive_dir", chosen));
        }
    });
    ui.section(
        &pane,
        "Transcripts",
        &[
            &*ui.switch(
                "Save each conversation as a file",
                "Transcripts can contain code and secrets. They stay on this Mac.",
                |s| s.archive_enabled,
                |_| Action::ToggleArchive,
            ),
            &*ui.row(&ui.titled(&ui.label("Folder"), &place), Some(&choose)),
        ],
    );
    let home = ui.home.clone();
    ui.show(move |s| {
        place.setStringValue(&NSString::from_str(&panes::folder(&s.archive_dir, &home)));
        dir.replace(s.archive_dir.clone());
    });
    pane
}

fn choose_folder(mtm: MainThreadMarker, start: &std::path::Path) -> Option<String> {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    panel.setCanCreateDirectories(true);
    panel.setPrompt(Some(&NSString::from_str("Choose")));
    // The folder itself may not have been made yet.
    let near = start.ancestors().find(|p| p.is_dir());
    if let Some(p) = near.and_then(|p| p.to_str()) {
        let url = NSURL::fileURLWithPath(&NSString::from_str(p));
        panel.setDirectoryURL(Some(&url));
    }
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    panel.URL()?.path().map(|p| p.to_string())
}

const KEYS_NOTE: &str = "These work in every app while the menu bar icon is showing.";
const RECORDING_NOTE: &str =
    "Press the new keys together. Delete turns the shortcut off, and Esc keeps the old one.";

/// The three shortcuts: the title, the setting, and where the state has it.
type ShortcutRow = (
    &'static str,
    &'static str,
    fn(&Shortcuts) -> &Option<String>,
);
const SHORTCUTS: [ShortcutRow; 3] = [
    ("Mute or unmute", "shortcut_mute", |s| &s.mute),
    ("Stop reading", "shortcut_stop", |s| &s.stop),
    ("Repeat last reply", "shortcut_repeat", |s| &s.repeat),
];

fn keys_title(keys: &Option<String>) -> Retained<NSString> {
    NSString::from_str(&keys.as_deref().map_or("Off".to_string(), shortcuts::pretty))
}

/// `Ok` with the setting's new value, or why these keys can't be used.
fn usable(keys: &str, setting: &str, now: &Shortcuts) -> Result<String, String> {
    let keys = match shortcuts::parse(keys) {
        Ok(Some(k)) => k,
        Ok(None) => return Ok(shortcuts::OFF.to_string()),
        Err(e) => return Err(format!("Not usable: {}.", e.why)),
    };
    match SHORTCUTS
        .iter()
        .find(|(_, other, get)| *other != setting && get(now).as_ref() == Some(&keys))
    {
        Some((title, ..)) => Err(format!(
            "{} is already used for \u{201C}{title}\u{201D}.",
            shortcuts::pretty(&keys)
        )),
        None => Ok(keys),
    }
}

fn shortcuts_pane(ui: &Rc<Ui>) -> Retained<NSStackView> {
    let pane = ui.pane();
    let note = ui.note(KEYS_NOTE);
    let now: Rc<RefCell<Shortcuts>> = Rc::default();
    let rows = SHORTCUTS.map(|(title, setting, get)| {
        let b = Recorder::new(ui.mtm);
        b.setTranslatesAutoresizingMaskIntoConstraints(false);
        b.setBezelStyle(NSBezelStyle::Push);
        b.widthAnchor()
            .constraintEqualToConstant(130.0)
            .setActive(true);
        record(ui, &b, setting, get, &note, &now);
        let (me, name) = (b.clone(), title);
        ui.show(move |s| {
            let keys = get(&s.shortcuts);
            if !me.ivars().on.get() {
                me.setTitle(&keys_title(keys));
            }
            let spoken = keys.as_deref().unwrap_or("off");
            me.setAccessibilityLabel(Some(&NSString::from_str(&format!("{name}: {spoken}"))));
        });
        ui.row(&ui.label(title), Some(&b))
    });
    ui.show(move |s| {
        now.replace(s.shortcuts.clone());
    });
    pane.addArrangedSubview(&ui.rows(&[&*rows[0], &*rows[1], &*rows[2]]));
    let reset = ui.button("Restore Defaults");
    let send = ui.send.clone();
    ui.on(&reset, move |_| send(Action::ResetShortcuts));
    let last = ui.row(&note, Some(&reset));
    last.widthAnchor()
        .constraintEqualToConstant(INNER)
        .setActive(true);
    pane.addArrangedSubview(&last);
    pane
}

/// Make `b` record new keys for `setting` when it is pressed.
fn record(
    ui: &Ui,
    b: &Retained<Recorder>,
    setting: &'static str,
    get: fn(&Shortcuts) -> &Option<String>,
    note: &Retained<NSTextField>,
    now: &Rc<RefCell<Shortcuts>>,
) {
    let stop = {
        let (recording, note) = (ui.recording.clone(), note.clone());
        move |b: &Recorder| {
            b.ivars().on.set(false);
            note.setStringValue(&NSString::from_str(KEYS_NOTE));
            recording(false);
        }
    };
    let (send, note2, now, me) = (
        ui.send.clone(),
        note.clone(),
        now.clone(),
        Weak::from_retained(b),
    );
    let ended = stop.clone();
    b.ivars().heard.replace(Some(Rc::new(move |press| {
        let Some(b) = me.load() else { return };
        let new = match press {
            Press::Cancel => None,
            Press::Clear => Some(shortcuts::OFF.to_string()),
            Press::Keys(k) => match usable(&k, setting, &now.borrow()) {
                Ok(v) => Some(v),
                Err(why) => {
                    // Keep listening: the next try may be the right one.
                    note2.setStringValue(&NSString::from_str(&why));
                    return;
                }
            },
        };
        ended(&b);
        match new {
            Some(v) => {
                b.setTitle(&keys_title(
                    &Some(v.clone()).filter(|v| v != shortcuts::OFF),
                ));
                send(Action::Set(setting, v));
            }
            None => b.setTitle(&keys_title(get(&now.borrow()))),
        }
    })));
    let (recording, note, me) = (ui.recording.clone(), note.clone(), Weak::from_retained(b));
    ui.on(b, move |_| {
        let Some(b) = me.load() else { return };
        if b.ivars().on.get() {
            b.tell(Press::Cancel);
            return;
        }
        // Another button that was recording stops when it loses the focus.
        if let Some(w) = b.window() {
            w.makeFirstResponder(None);
            b.ivars().on.set(true);
            w.makeFirstResponder(Some(&b));
        }
        b.setTitle(&NSString::from_str("Press keys\u{2026}"));
        note.setStringValue(&NSString::from_str(RECORDING_NOTE));
        recording(true);
    });
}

fn updates_pane(ui: &Rc<Ui>) -> Retained<NSStackView> {
    let pane = ui.pane();
    let title = ui.heading(&format!("{TITLE} {}", env!("CARGO_PKG_VERSION")));
    let (note, go) = (ui.note(""), ui.button("Check Now"));
    ui.follow(&note, &go, |s| Some(panes::updates(s)));
    let me = go.clone();
    ui.show(move |s| {
        // Return's button is the coloured one: only when there is something new.
        me.setKeyEquivalent(&NSString::from_str(if s.update.is_some() {
            "\r"
        } else {
            ""
        }));
    });
    let words = ui.titled(&title, &note);
    words.insertArrangedSubview_atIndex(&ui.note(crate::SAID), 1);
    let left = ui.stack(NSUserInterfaceLayoutOrientation::Horizontal, 12.0);
    if let Some(image) = app_image(48) {
        let icon = NSImageView::imageViewWithImage(&image, ui.mtm);
        icon.setTranslatesAutoresizingMaskIntoConstraints(false);
        left.addArrangedSubview(&icon);
    }
    left.addArrangedSubview(&words);
    pane.addArrangedSubview(&ui.rows(&[&*ui.row(&left, Some(&go))]));

    let how = ui.label(panes::installed_with(&this_install()).0);
    how.setTextColor(Some(&NSColor::secondaryLabelColor()));
    pane.addArrangedSubview(&ui.rows(&[
        &*ui.switch(
            "Check for updates automatically",
            "Asks only for the version number. Nothing about you is sent.",
            |s| s.check_updates,
            |on| Action::Set("check_updates", on.to_string()),
        ),
        &*ui.row(&ui.label("Installed with"), Some(&how)),
    ]));
    pane
}

/// Alerts show it. Without an app bundle, macOS would use a plain folder.
fn use_app_icon(mtm: MainThreadMarker) {
    if let Some(image) = app_image(256) {
        // SAFETY: a live image.
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
    }
}

/// The app was opened from a place it won't stay: say where it belongs.
pub fn ask_to_move() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.finishLaunching(); // no event loop does it here, and without it nothing can come to the front
    use_app_icon(mtm);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&format!(
        "Move {TITLE} to your Applications folder"
    )));
    alert.setInformativeText(&NSString::from_str(
        "Claude Code has to find it there. Drag it into Applications, then open it again.",
    ));
    alert.addButtonWithTitle(&NSString::from_str("Quit"));
    #[allow(deprecated)] // as in `open`
    app.activateIgnoringOtherApps(true);
    alert.runModal();
}

/// The window. Closing it only hides it, so it reopens on the same pane.
pub struct SettingsWindow {
    window: Retained<Window>,
    panes: Retained<Panes>,
    ui: Rc<Ui>,
    rows: Rc<RefCell<Vec<VoiceRow>>>,
}

impl SettingsWindow {
    /// `None` off the main thread. `send` runs an action in the background;
    /// `recording` hears when the global shortcuts must be let go of.
    pub fn new(
        send: Rc<dyn Fn(Action)>,
        recording: Rc<dyn Fn(bool)>,
        home: PathBuf,
        s: &MenuState,
    ) -> Option<SettingsWindow> {
        let mtm = MainThreadMarker::new()?;
        let ui = Rc::new(Ui {
            mtm,
            target: Target::new(mtm),
            send,
            recording,
            home,
            refresh: RefCell::default(),
        });
        use_app_icon(mtm);
        let rows = Rc::default();
        let panes = Panes::new(mtm);
        panes.setTabStyle(NSTabViewControllerTabStyle::Toolbar);
        panes.add("General", "gearshape", general_pane(&ui));
        panes.add("Voice", "waveform", voice_pane(&ui, &rows));
        panes.add("Reading", "text.alignleft", reading_pane(&ui));
        panes.add("Shortcuts", "keyboard", shortcuts_pane(&ui));
        panes.add("Updates", "arrow.down.circle", updates_pane(&ui));

        // SAFETY: NSWindow's constructor, on our subclass, with the type it takes.
        let window: Retained<Window> =
            unsafe { msg_send![Window::class(), windowWithContentViewController: &*panes] };
        // No minimise or zoom button: Apple's advice for settings windows.
        window.setStyleMask(NSWindowStyleMask::Titled | NSWindowStyleMask::Closable);
        window.setToolbarStyle(NSWindowToolbarStyle::Preference);
        // SAFETY: we own the window, so closing must not release it.
        unsafe { window.setReleasedWhenClosed(false) };
        let this = SettingsWindow {
            window,
            panes,
            ui,
            rows,
        };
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
        if !self.window.isVisible() {
            // Something may have been installed in a terminal since.
            std::thread::spawn(crate::engine::kokoro::phonemize::ask_again);
            self.window.layoutIfNeeded();
            show_chosen(&self.rows.borrow());
        }
        let app = NSApplication::sharedApplication(self.ui.mtm);
        #[allow(deprecated)] // `activate` leaves a menu-bar app's windows behind.
        app.activateIgnoringOtherApps(true);
        self.window.makeKeyAndOrderFront(None);
    }
}
