pub mod analyze;
pub mod chain;
pub mod codec;
pub mod color;
pub mod corrupt;
pub mod export;
pub mod fry;
pub mod jitter;
pub mod lifecycle;
pub mod profiles;
pub mod resample;
pub mod route;

pub use analyze::{
    analyze_image, analyze_image_with_ref, compute_amplified_diff, compute_ela,
    compute_ssimulacra2, ForensicReport,
};
pub use chain::{run_chain, ChainOp, ChainRecipe, ChainStepOutput, CHAIN_RECIPE_VERSION};
pub use codec::{
    composite_rgba_pixel, decode_image_bytes, roundtrip, roundtrip_avif, roundtrip_jpeg,
    roundtrip_png, roundtrip_webp, CodecFormat, EncodedFrame,
};
pub use color::{apply_matrix_mismatch, MatrixMismatch};
pub use export::{
    export_chain_bundle, export_lifecycle_bundle, export_route_bundle, ExportSummary,
};
pub use fry::{run_fry, run_fry_with_preview, FryLevel, FryPassOutput, FryResult};
pub use lifecycle::{
    run_lifecycle, run_lifecycle_with_preview, run_lifecycle_with_progress, LifecycleRun,
    StageOutput, Surface,
};
pub use profiles::{
    all_profiles, builtin_catalog, find_profile, PlatformCatalog, PlatformProfile, RoutePreset,
};
pub use resample::{
    apply_dpr_scale, apply_letterbox_aspect, resize_cap_long_edge, resize_exact, ResampleFilter,
};
pub use route::{
    run_route, run_route_with_preview, run_route_with_progress, RouteHopOutput, RouteRun,
};
