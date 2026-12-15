#![allow(dead_code)]
use claudible::login_item::LaunchCtl;
use claudible::prompt::Prompter;
use claudible::Result;
use std::cell::RefCell;
use std::path::Path;

/// Scripted prompter: answers confirms by substring match, records everything.
pub struct Script {
    pub engine_choice: usize,
    pub confirms: Vec<(&'static str, bool)>,
    pub log: RefCell<Vec<String>>,
}

impl Script {
    pub fn new(engine_choice: usize, confirms: Vec<(&'static str, bool)>) -> Self {
        Script {
            engine_choice,
            confirms,
            log: RefCell::new(Vec::new()),
        }
    }
    pub fn questions(&self) -> Vec<String> {
        self.log.borrow().clone()
    }
}

impl Prompter for Script {
    fn confirm(&self, q: &str, default: bool) -> bool {
        self.log.borrow_mut().push(format!("confirm: {q}"));
        self.confirms
            .iter()
            .find(|(k, _)| q.contains(k))
            .map(|(_, v)| *v)
            .unwrap_or(default)
    }
    fn choose(&self, q: &str, opts: &[&str], default: usize) -> usize {
        self.log
            .borrow_mut()
            .push(format!("choose: {q} {opts:?} default={default}"));
        self.engine_choice
    }
    fn info(&self, msg: &str) {
        self.log.borrow_mut().push(format!("info: {msg}"));
    }
}

#[derive(Default)]
pub struct FakeCtl {
    pub calls: RefCell<Vec<String>>,
}

impl LaunchCtl for FakeCtl {
    fn bootstrap(&self, plist: &Path) -> Result<()> {
        self.calls
            .borrow_mut()
            .push(format!("bootstrap {}", plist.display()));
        Ok(())
    }
    fn bootout(&self, label: &str) -> Result<()> {
        self.calls.borrow_mut().push(format!("bootout {label}"));
        Ok(())
    }
}

/// Launchctl whose bootstrap always fails.
pub struct FailingCtl;

impl LaunchCtl for FailingCtl {
    fn bootstrap(&self, _plist: &Path) -> Result<()> {
        Err(claudible::ClaudibleError::new(
            "Can't start the menu-bar app at login",
            "launchctl: no GUI session",
            "Log in at the Mac and re-run `claudible setup`",
        ))
    }
    fn bootout(&self, _label: &str) -> Result<()> {
        Ok(())
    }
}

/// Model installer that records calls and returns a canned result.
pub struct FakeInstaller {
    pub calls: std::cell::Cell<u32>,
    pub fail: bool,
}

impl FakeInstaller {
    pub fn ok() -> Self {
        FakeInstaller {
            calls: std::cell::Cell::new(0),
            fail: false,
        }
    }
    pub fn failing() -> Self {
        FakeInstaller {
            calls: std::cell::Cell::new(0),
            fail: true,
        }
    }
}

impl claudible::models::ModelInstaller for FakeInstaller {
    fn install(
        &self,
        _paths: &claudible::paths::Paths,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<()> {
        self.calls.set(self.calls.get() + 1);
        if self.fail {
            return Err(claudible::ClaudibleError::new(
                "Can't download the Kokoro voice",
                "no network",
                "Check your network",
            ));
        }
        for i in 0..=10 {
            progress(i * 10, 100);
        }
        Ok(())
    }
}

/// Records spawn requests instead of starting processes.
#[derive(Default)]
pub struct FakeSpawner {
    pub calls: RefCell<Vec<(std::path::PathBuf, Vec<String>)>>,
}

impl claudible::menubar::actions::Spawner for FakeSpawner {
    fn spawn(&self, bin: &Path, args: &[&str]) -> Result<()> {
        self.calls.borrow_mut().push((
            bin.to_path_buf(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        Ok(())
    }
}

/// Records notifications instead of showing them.
#[derive(Default)]
pub struct FakeNotifier {
    pub calls: RefCell<Vec<(String, String)>>,
}

impl claudible::notify::Notifier for FakeNotifier {
    fn notify(&self, title: &str, body: &str) {
        self.calls
            .borrow_mut()
            .push((title.to_string(), body.to_string()));
    }
}

impl FakeNotifier {
    pub fn bodies(&self) -> Vec<String> {
        self.calls.borrow().iter().map(|(_, b)| b.clone()).collect()
    }
}
