//! Shared `wgpu` instance, adapter and device initialization before Slint platform setup.

use crate::StageError;

/// Options controlling pre-`select()` `wgpu` device probing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuConfig {
    /// Allow `wgpu::DeviceType::Cpu` adapters (primarily for software Vulkan/lavapipe tests).
    pub allow_cpu_adapter: bool,
}

/// Live `wgpu` context handed to Slint via `WGPUConfiguration::Manual` and reused by [`crate::VelloStage`].
#[derive(Debug)]
pub struct GpuContext {
    /// Active `wgpu` instance.
    pub instance: wgpu::Instance,
    /// Selected adapter.
    pub adapter: wgpu::Adapter,
    /// Logical device supporting compute shaders required by Vello.
    pub device: wgpu::Device,
    /// Submission queue shared between Vello and Slint.
    pub queue: wgpu::Queue,
    /// Metadata about the chosen GPU adapter.
    pub adapter_info: wgpu::AdapterInfo,
    /// Whether `TIMESTAMP_QUERY` is enabled.
    pub has_timestamp_query: bool,
    /// Whether `TIMESTAMP_QUERY_INSIDE_ENCODERS` is enabled.
    pub has_encoder_timestamps: bool,
}

/// Initializes a `wgpu::Device` meeting Vello's compute-shader and `Limits::default()` requirements.
pub fn init_gpu(cfg: &GpuConfig) -> Result<GpuContext, StageError> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::PRIMARY,
        ..wgpu::InstanceDescriptor::new_without_display_handle_from_env()
    });

    let adapter = pollster::block_on(wgpu::util::initialize_adapter_from_env_or_default(&instance, None))
        .map_err(|e| StageError::GpuInit(format!("no suitable wgpu adapter: {e}")))?;

    let adapter_info = adapter.get_info();
    if !cfg.allow_cpu_adapter && adapter_info.device_type == wgpu::DeviceType::Cpu {
        return Err(StageError::GpuInit(format!(
            "CPU adapter '{}' skipped (run with --cpu or allow_cpu_adapter)",
            adapter_info.name
        )));
    }

    let downlevel = adapter.get_downlevel_capabilities();
    if !downlevel.flags.contains(wgpu::DownlevelFlags::COMPUTE_SHADERS) {
        return Err(StageError::GpuInit(format!(
            "adapter '{}' lacks compute shader support required by Vello",
            adapter_info.name
        )));
    }

    let adapter_limits = adapter.limits();
    let required_limits = wgpu::Limits::default();
    if !required_limits.check_limits(&adapter_limits) {
        return Err(StageError::GpuInit(format!(
            "adapter '{}' does not meet wgpu::Limits::default()",
            adapter_info.name
        )));
    }

    let wanted_features = wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    let supported_features = adapter.features();
    let required_features = supported_features & wanted_features;

    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("sorte-wgpu-device"),
        required_features,
        required_limits: required_limits.using_resolution(adapter_limits),
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
    }))
    .map_err(|e| StageError::GpuInit(format!("request_device failed: {e}")))?;

    // Prime wgpu-core's debug `SNATCH_LOCK_TRACE` thread-local before callers register
    // thread-local contexts (such as Slint's `GLOBAL_CONTEXT`) that own `device`, so LIFO
    // TLS teardown drops `device` while `SNATCH_LOCK_TRACE` is still alive.
    let _ = device.poll(wgpu::PollType::Poll);

    let active = device.features();
    Ok(GpuContext {
        instance,
        adapter,
        device,
        queue,
        adapter_info,
        has_timestamp_query: active.contains(wgpu::Features::TIMESTAMP_QUERY),
        has_encoder_timestamps: active.contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS),
    })
}
