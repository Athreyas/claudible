//! ONNX Runtime session wrapper. The ~0.8 s session creation happens lazily on
//! the first `synth` call.
use super::Synth;
use crate::{ClaudibleError, Result};
use ort::session::builder::AutoDevicePolicy;
use ort::session::Session;
use ort::value::Tensor;
use std::path::PathBuf;
use std::sync::Mutex;

pub struct OrtSynth {
    model: PathBuf,
    session: Mutex<Option<Session>>,
}

fn ort_err(what: &str, e: impl std::fmt::Display) -> ClaudibleError {
    ClaudibleError::new(
        what,
        e.to_string(),
        "Re-run `claudible kokoro install`, or set `engine = \"say\"` in the config",
    )
}

impl OrtSynth {
    pub fn new(model: PathBuf) -> Self {
        Self {
            model,
            session: Mutex::new(None),
        }
    }

    fn open(&self) -> Result<Session> {
        let env = ort::environment::init()
            .with_name("claudible")
            .build()
            .map_err(|e| ort_err("Can't start ONNX Runtime", e))?;
        Session::builder(&env)
            .and_then(|b| {
                // The builder defaults to the MaxEfficiency auto policy, which
                // registers CoreML on macOS; PreferCPU turns that off. The CPU
                // provider below only configures the CPU memory arena.
                b.with_auto_device(AutoDevicePolicy::PreferCPU)?
                    .with_execution_providers([ort::ep::CPU::default().build()])?
                    .commit_from_file(&self.model)
            })
            .map_err(|e| ort_err("Can't load the Kokoro model", e))
    }
}

impl Synth for OrtSynth {
    fn synth(&self, tokens: &[i64], style: &[f32], speed: f32) -> Result<Vec<f32>> {
        let mut guard = self.session.lock().unwrap_or_else(|p| p.into_inner());
        if guard.is_none() {
            *guard = Some(self.open()?);
        }
        let Some(session) = guard.as_mut() else {
            return Err(ort_err("Can't load the Kokoro model", "no session"));
        };
        let fail = |e: ort::Error| ort_err("Kokoro synthesis failed", e);
        let t = Tensor::from_array(([1usize, tokens.len()], tokens.to_vec().into_boxed_slice()))
            .map_err(fail)?;
        let s = Tensor::from_array(([1usize, style.len()], style.to_vec().into_boxed_slice()))
            .map_err(fail)?;
        let sp = Tensor::from_array(([1usize], vec![speed].into_boxed_slice())).map_err(fail)?;
        let outs = session
            .run(ort::inputs! { "tokens" => t, "style" => s, "speed" => sp })
            .map_err(fail)?;
        let (_, audio) = outs[0].try_extract_tensor::<f32>().map_err(fail)?;
        Ok(audio.to_vec())
    }
}
