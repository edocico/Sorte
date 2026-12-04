//! GPU and CPU scene renderers for `sorte_pickers::Frame`: Vello 0.12 on `wgpu` with rotational
//! motion blur, `vello_cpu` fallback rasterization, and the F12 debug telemetry overlay.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod blur;
mod cpu_stage;
mod gpu;
mod overlay;
mod vello_stage;

pub use cpu_stage::{CpuRenderStats, CpuStage};
pub use gpu::{GpuConfig, GpuContext, init_gpu};
pub use overlay::{DebugStats, draw_debug_overlay};
pub use vello_stage::{RenderOutput, StageConfig, VelloStage};

/// Errors returned while initializing or executing a [`VelloStage`] GPU pass.
#[derive(Debug, thiserror::Error)]
pub enum StageError {
    /// No compatible `wgpu` adapter/device was available.
    #[error("GPU initialization failed: {0}")]
    GpuInit(String),

    /// Vello GPU renderer construction failed.
    #[error("Vello renderer initialization failed: {0}")]
    VelloInit(String),

    /// Rendering a `Frame` on Vello GPU failed.
    #[error("Vello render failed: {0}")]
    VelloRender(String),
}
