//! Runs ONNX files with rten.

use crate::{AiError, Result};
use rten::{Model, ModelOptions, NodeId, RunOptions, ShapeInferenceMode, ThreadPool, Value, ValueOrView};
use rten_tensor::Tensor;
use std::path::Path;
use std::sync::Arc;

/// Runs the model once, inside `Net::many`.
pub(crate) type Runner<'a> = dyn Fn(Vec<(NodeId, ValueOrView)>, &[NodeId]) -> Result<Vec<Value>> + 'a;

pub(crate) struct Net {
    model: Model,
}

/// All operators. The voices need one that rten does not offer in a smaller set.
fn options() -> ModelOptions {
    ModelOptions::with_all_ops()
}

impl Net {
    /// A model from `assets`. These are checked by tests, so a failure here is a build fault.
    pub fn bundled(data: &'static [u8]) -> Net {
        Net::alone(|| options().load_static_slice(data).expect("a built-in model is damaged"))
    }

    /// Like `bundled`, for a file packed by `tight`.
    pub fn packed(data: &'static [u8]) -> Net {
        Net::alone(|| {
            let mut o = options();
            o.prepack_weights(true);
            o.load(super::tight::unpack(data)).expect("a built-in model is damaged")
        })
    }

    /// Reading a model uses rayon. A worker of the shared pool takes on other work while it waits, and that work may need this very model.
    /// So it is read on a thread and a pool of its own.
    fn alone(load: impl Fn() -> Model + Sync + Send) -> Net {
        let run = || match rayon::ThreadPoolBuilder::new().num_threads(1).build() {
            Ok(pool) => pool.install(&load),
            Err(_) => load(),
        };
        Net { model: std::thread::scope(|s| s.spawn(run).join()).expect("a built-in model is damaged") }
    }

    pub fn open(path: &Path) -> Result<Net> {
        Net::load(path, |_| {}, true)
    }

    /// Opens a file after `edit` changed its bytes.
    pub fn open_with(path: &Path, edit: impl FnOnce(&mut [u8])) -> Result<Net> {
        Net::load(path, edit, true)
    }

    /// Opens a file without working out sizes ahead. rten 0.28 gives a quantised LSTM that runs both ways half its real size there.
    pub fn open_unsized(path: &Path) -> Result<Net> {
        Net::load(path, |_| {}, false)
    }

    fn load(path: &Path, edit: impl FnOnce(&mut [u8]), sizes: bool) -> Result<Net> {
        let bad = |e: &dyn std::fmt::Display| {
            AiError::Failed(format!("The model file '{}' could not be read ({e}). Remove the model and download it again.", path.display()))
        };
        let mut data = std::fs::read(path).map_err(|e| bad(&e))?;
        edit(&mut data);
        let mut o = options();
        o.prepack_weights(true);
        o.shape_inference(if sizes { ShapeInferenceMode::On } else { ShapeInferenceMode::Off });
        Ok(Net { model: o.load(data).map_err(|e| bad(&e))? })
    }

    pub fn id(&self, name: &str) -> Result<NodeId> {
        self.model.node_id(name).map_err(|_| AiError::Failed(format!("The model has no part called '{name}'. Remove the model and download it again.")))
    }

    pub fn outputs(&self) -> &[NodeId] {
        self.model.output_ids()
    }

    pub fn input(&self, index: usize) -> NodeId {
        self.model.input_ids()[index]
    }

    pub fn meta(&self, key: &str) -> Option<String> {
        self.model.metadata().get(key).map(str::to_owned)
    }

    pub fn run(&self, inputs: Vec<(NodeId, ValueOrView)>, outputs: &[NodeId]) -> Result<Vec<Value>> {
        self.run_with(inputs, outputs, None)
    }

    fn run_with(&self, inputs: Vec<(NodeId, ValueOrView)>, outputs: &[NodeId], o: Option<RunOptions>) -> Result<Vec<Value>> {
        self.model.run(inputs, outputs, o).map_err(|e| AiError::Failed(format!("The model stopped with an error: {e}")))
    }

    /// Thousands of tiny runs in a row. They stay on one thread, because handing each one to the shared threads takes longer than the run.
    pub fn many<T: Send>(&self, work: impl FnOnce(&Runner) -> T + Send) -> T {
        let pool = Arc::new(ThreadPool::with_num_threads(1));
        pool.run(|| work(&|inputs, outputs| self.run_with(inputs, outputs, Some(RunOptions::default().with_thread_pool(Some(pool.clone()))))))
    }
}

/// Hands the memory of closed models back to the computer when it goes away. The allocator of Linux would keep gigabytes of it.
pub(crate) struct Tidy;

impl Drop for Tidy {
    fn drop(&mut self) {
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        {
            unsafe extern "C" {
                fn malloc_trim(keep: usize) -> i32;
            }
            // SAFETY: Any thread may call this at any time. It only touches memory that nobody uses.
            unsafe { malloc_trim(0) };
        }
    }
}

pub(crate) fn floats(v: Value) -> Result<Tensor<f32>> {
    v.into_tensor::<f32>().ok_or_else(|| AiError::Failed("The model gave an answer of the wrong kind.".into()))
}

/// Values of a tensor in row-major order.
pub(crate) fn flat(v: Value) -> Result<Vec<f32>> {
    Ok(floats(v)?.into_data())
}
