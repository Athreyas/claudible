use sezit::paths::Paths;
use std::path::Path;

#[test]
fn paths_under_root_use_spec_layout() {
    let r = Path::new("/r");
    let p = Paths::under(r);
    assert_eq!(p.config_dir, r.join(".config/sezit"));
    assert_eq!(p.config_file, r.join(".config/sezit/config.toml"));
    assert_eq!(p.mute_flag, r.join(".config/sezit/muted"));
    assert_eq!(p.models_dir, r.join(".local/share/sezit/models"));
    assert_eq!(p.state_dir, r.join(".local/state/sezit"));
    assert_eq!(p.log_file, r.join(".local/state/sezit/sezit.log"));
    assert_eq!(p.last_reply, r.join(".local/state/sezit/last.txt"));
    assert_eq!(p.claude_dir, r.join(".claude"));
    assert_eq!(p.claude_settings, r.join(".claude/settings.json"));
    assert_eq!(p.launch_agents, r.join("Library/LaunchAgents"));
}

// Single test touching env vars so parallel tests cannot race on them.
#[test]
fn from_env_honors_overrides() {
    std::env::set_var("SEZIT_HOME", "/ch");
    std::env::set_var("CLAUDE_HOME", "/cl");
    let p = Paths::from_env();
    assert_eq!(p.config_file, Path::new("/ch/.config/sezit/config.toml"));
    assert_eq!(p.claude_dir, Path::new("/cl"));
    assert_eq!(p.claude_settings, Path::new("/cl/settings.json"));
    assert_eq!(p.launch_agents, Path::new("/ch/Library/LaunchAgents"));

    std::env::remove_var("CLAUDE_HOME");
    let p = Paths::from_env();
    assert_eq!(p.claude_dir, Path::new("/ch/.claude"));
}
