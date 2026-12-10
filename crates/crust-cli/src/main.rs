use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use crust_core::{
    all_profiles, analyze_image, analyze_image_with_ref, decode_image_bytes,
    export_lifecycle_bundle, export_route_bundle, run_fry, run_lifecycle, run_route, FryLevel,
    RoutePreset, Surface,
};
use rand::Rng;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "crust",
    version,
    about = "Event-driven internet image lifecycle simulator & forensic profiler"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Copy, Clone, ValueEnum)]
enum SurfaceArg {
    Natural,
    Medium,
}

impl From<SurfaceArg> for Surface {
    fn from(v: SurfaceArg) -> Self {
        match v {
            SurfaceArg::Natural => Surface::Natural,
            SurfaceArg::Medium => Surface::Medium,
        }
    }
}

#[derive(Copy, Clone, ValueEnum)]
enum FryLevelArg {
    Classic,
    Deepfried,
    Lowres,
}

impl From<FryLevelArg> for FryLevel {
    fn from(v: FryLevelArg) -> Self {
        match v {
            FryLevelArg::Classic => FryLevel::Classic,
            FryLevelArg::Deepfried => FryLevel::DeepFried,
            FryLevelArg::Lowres => FryLevel::LowRes,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Run the 2006-2024 internet lifecycle simulator and export a full bundle (supports batch files/dirs)
    Life {
        /// One or more input image paths or directories (JPEG, PNG, WebP, GIF, AVIF)
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Output directory (for batch inputs, each image gets a named subdirectory)
        #[arg(long)]
        out: PathBuf,
        /// Target lifecycle surface
        #[arg(long, value_enum, default_value_t = SurfaceArg::Natural)]
        surface: SurfaceArg,
        /// Deterministic RNG seed (random if omitted)
        #[arg(long)]
        seed: Option<u64>,
    },
    /// Run a composable custom chain of platform profiles (supports batch files/dirs and --bundle)
    Route {
        /// One or more input image paths or directories
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Comma-separated platform profile IDs (see `crust profiles`)
        #[arg(long, value_delimiter = ',')]
        via: Vec<String>,
        /// Optional JSON route preset file (overrides hops)
        #[arg(long)]
        preset: Option<PathBuf>,
        /// Output file path (single file) or output directory (batch mode or --bundle)
        #[arg(long)]
        out: PathBuf,
        /// Export full timeline/, manifest.json, contact_sheet.jpg, decay.gif bundle
        #[arg(long)]
        bundle: bool,
        /// Deterministic RNG seed (random if omitted)
        #[arg(long)]
        seed: Option<u64>,
    },
    /// Run a multi-generation deep-fry preset (supports batch files/dirs)
    Fry {
        /// One or more input image paths or directories
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Output JPEG file path (single file) or output directory (batch mode)
        #[arg(long)]
        out: PathBuf,
        /// Deep-fry preset level
        #[arg(long, value_enum, default_value_t = FryLevelArg::Classic)]
        level: FryLevelArg,
        /// Deterministic RNG seed (random if omitted)
        #[arg(long)]
        seed: Option<u64>,
    },
    /// Inspect forensic metrics (dims, bpp, B/px, JPEG DQT QF, encoder fingerprint, Laplacian, blockiness, SSIMULACRA2)
    Analyze {
        /// Optional reference original image for SSIMULACRA2 scoring
        #[arg(long = "ref")]
        reference: Option<PathBuf>,
        /// One or more image files to analyze
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// List all built-in platform profiles
    Profiles {
        /// Emit raw JSON instead of a formatted table
        #[arg(long)]
        json: bool,
    },
}

fn is_supported_image_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "avif" | "gif"
            )
        })
        .unwrap_or(false)
}

/// Expand input paths, walking one level into any directory passed on the CLI.
fn collect_input_files(inputs: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for path in inputs {
        if path.is_dir() {
            let mut entries: Vec<PathBuf> = fs::read_dir(path)
                .with_context(|| format!("failed to read directory {}", path.display()))?
                .filter_map(|e| e.ok().map(|entry| entry.path()))
                .filter(|p| p.is_file() && is_supported_image_ext(p))
                .collect();
            entries.sort();
            files.extend(entries);
        } else {
            files.push(path.clone());
        }
    }
    if files.is_empty() {
        bail!("no supported image files found in inputs");
    }
    Ok(files)
}

fn file_stem_or_default(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("image")
        .to_string()
}

fn load_rgb_and_bytes(path: &Path) -> Result<(image::RgbImage, Vec<u8>)> {
    let bytes = fs::read(path).with_context(|| format!("failed to read {}", path.display()))?;
    let img = decode_image_bytes(&bytes)
        .with_context(|| format!("failed to decode image {}", path.display()))?;
    Ok((img, bytes))
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Life {
            inputs,
            out,
            surface,
            seed,
        } => {
            let files = collect_input_files(&inputs)?;
            let batch = files.len() > 1 || inputs.iter().any(|p| p.is_dir());
            let base_seed = seed.unwrap_or_else(|| rand::thread_rng().gen());

            for input in files {
                let (img, raw_bytes) = load_rgb_and_bytes(&input)?;
                let src_report = analyze_image(&raw_bytes, &img);
                let run = run_lifecycle(&img, surface.into(), base_seed)?;
                let target_dir = if batch {
                    out.join(file_stem_or_default(&input))
                } else {
                    out.clone()
                };
                let summary = export_lifecycle_bundle(&target_dir, &src_report, &run)?;
                let final_stage = run.final_stage();

                println!(
                    "Lifecycle complete [{}] (surface={}, seed={}, stages={})",
                    input.display(),
                    run.surface.as_str(),
                    run.seed,
                    run.stages.len()
                );
                println!(
                    "  Final: {}x{} | {:.2} KB | {:.2} bpp ({:.2} B/px) | Laplacian {:.1} | Block {:.2} (peak {:.2}@{}px) | SSIM2 {}",
                    final_stage.report.width,
                    final_stage.report.height,
                    final_stage.report.file_bytes as f64 / 1024.0,
                    final_stage.report.bpp,
                    final_stage.report.bytes_per_px,
                    final_stage.report.laplacian_sharpness,
                    final_stage.report.blockiness,
                    final_stage.report.peak_blockiness,
                    final_stage.report.peak_block_period,
                    final_stage
                        .report
                        .ssimulacra2
                        .map(|v| format!("{:.1}", v))
                        .unwrap_or_else(|| "-".to_string()),
                );
                println!("  Bundle written to: {}", summary.out_dir.display());
            }
        }
        Commands::Route {
            inputs,
            mut via,
            preset,
            out,
            bundle,
            seed,
        } => {
            if let Some(preset_path) = preset {
                let raw = fs::read_to_string(&preset_path)
                    .with_context(|| format!("failed to read preset {}", preset_path.display()))?;
                let parsed: RoutePreset = serde_json::from_str(&raw)
                    .with_context(|| format!("invalid JSON preset {}", preset_path.display()))?;
                via = parsed.hops;
            }
            if via.is_empty() {
                bail!("provide at least one profile via `--via` or `--preset`");
            }

            let files = collect_input_files(&inputs)?;
            let batch = files.len() > 1 || inputs.iter().any(|p| p.is_dir());
            let base_seed = seed.unwrap_or_else(|| rand::thread_rng().gen());

            for input in files {
                let (img, raw_bytes) = load_rgb_and_bytes(&input)?;
                let run = run_route(&img, &via, base_seed)?;
                let final_hop = run.final_hop();

                if bundle {
                    let src_report = analyze_image(&raw_bytes, &img);
                    let target_dir = if batch {
                        out.join(file_stem_or_default(&input))
                    } else {
                        out.clone()
                    };
                    let summary = export_route_bundle(&target_dir, &src_report, &run)?;
                    println!(
                        "Route bundle complete [{}] ({} hops, seed={}) -> {}",
                        input.display(),
                        run.hops.len(),
                        run.seed,
                        summary.out_dir.display()
                    );
                } else {
                    let out_path = if batch {
                        let ext = final_hop.frame.format.extension();
                        out.join(format!("{}_routed.{}", file_stem_or_default(&input), ext))
                    } else {
                        out.clone()
                    };
                    if let Some(parent) = out_path.parent() {
                        if !parent.as_os_str().is_empty() {
                            fs::create_dir_all(parent)?;
                        }
                    }
                    fs::write(&out_path, &final_hop.frame.bytes)
                        .with_context(|| format!("failed to write {}", out_path.display()))?;
                    println!(
                        "Route complete [{}] ({} hops, seed={}) -> {}",
                        input.display(),
                        run.hops.len(),
                        run.seed,
                        out_path.display()
                    );
                }

                println!(
                    "  Final: {}x{} | {:.2} KB | {:.2} bpp | Laplacian {:.1} | Block {:.2} (peak {:.2}@{}px) | SSIM2 {}",
                    final_hop.report.width,
                    final_hop.report.height,
                    final_hop.report.file_bytes as f64 / 1024.0,
                    final_hop.report.bpp,
                    final_hop.report.laplacian_sharpness,
                    final_hop.report.blockiness,
                    final_hop.report.peak_blockiness,
                    final_hop.report.peak_block_period,
                    final_hop
                        .report
                        .ssimulacra2
                        .map(|v| format!("{:.1}", v))
                        .unwrap_or_else(|| "-".to_string()),
                );
            }
        }
        Commands::Fry {
            inputs,
            out,
            level,
            seed,
        } => {
            let files = collect_input_files(&inputs)?;
            let batch = files.len() > 1 || inputs.iter().any(|p| p.is_dir());
            let base_seed = seed.unwrap_or_else(|| rand::thread_rng().gen());

            for input in files {
                let (img, _) = load_rgb_and_bytes(&input)?;
                let res = run_fry(&img, level.into(), base_seed)?;
                let out_path = if batch {
                    out.join(format!(
                        "{}_{}.jpg",
                        file_stem_or_default(&input),
                        res.level.as_str()
                    ))
                } else {
                    out.clone()
                };
                if let Some(parent) = out_path.parent() {
                    if !parent.as_os_str().is_empty() {
                        fs::create_dir_all(parent)?;
                    }
                }
                fs::write(&out_path, &res.frame.bytes)
                    .with_context(|| format!("failed to write {}", out_path.display()))?;

                println!(
                    "Fry complete [{}] (level={}, seed={}) -> {}",
                    input.display(),
                    res.level.as_str(),
                    base_seed,
                    out_path.display()
                );
                println!(
                    "  Final: {}x{} | {:.2} KB | {:.2} bpp | Laplacian {:.1} | Block {:.2} (peak {:.2}@{}px) | SSIM2 {}",
                    res.report.width,
                    res.report.height,
                    res.report.file_bytes as f64 / 1024.0,
                    res.report.bpp,
                    res.report.laplacian_sharpness,
                    res.report.blockiness,
                    res.report.peak_blockiness,
                    res.report.peak_block_period,
                    res.report
                        .ssimulacra2
                        .map(|v| format!("{:.1}", v))
                        .unwrap_or_else(|| "-".to_string()),
                );
            }
        }
        Commands::Analyze { reference, files } => {
            let ref_img = match reference {
                Some(ref_path) => Some(load_rgb_and_bytes(&ref_path)?.0),
                None => None,
            };

            println!(
                "{:<26} {:>10} {:>7} {:>6} {:>6} {:>7} {:>5} {:>9} {:>6} {:>10} {:>6}  ENCODER",
                "FILE",
                "DIMS",
                "KB",
                "BPP",
                "B/PX",
                "qY/qC",
                "SCAN",
                "LAPLACIAN",
                "BLK8",
                "PEAK_BLK",
                "SSIM2"
            );
            for path in files {
                let (img, bytes) = load_rgb_and_bytes(&path)?;
                let r = match &ref_img {
                    Some(orig) => analyze_image_with_ref(&bytes, &img, orig),
                    None => analyze_image(&bytes, &img),
                };
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("unknown");
                let dims = format!("{}x{}", r.width, r.height);
                let q_str = match (r.q_luma, r.q_chroma) {
                    (Some(y), Some(c)) => format!("{}/{}", y, c),
                    (Some(y), None) => format!("{}/-", y),
                    _ => "-".to_string(),
                };
                let scan = match r.progressive {
                    Some(true) => "prog",
                    Some(false) => "base",
                    None => "-",
                };
                let peak = format!("{:.2}@{}p", r.peak_blockiness, r.peak_block_period);
                let ssim2 = r
                    .ssimulacra2
                    .map(|v| format!("{:.1}", v))
                    .unwrap_or_else(|| "-".to_string());
                let encoder = r.encoder_fingerprint.as_deref().unwrap_or("-");
                println!(
                    "{:<26} {:>10} {:>7.1} {:>6.2} {:>6.2} {:>7} {:>5} {:>9.1} {:>6.2} {:>10} {:>6}  {}",
                    name,
                    dims,
                    r.file_bytes as f64 / 1024.0,
                    r.bpp,
                    r.bytes_per_px,
                    q_str,
                    scan,
                    r.laplacian_sharpness,
                    r.blockiness,
                    peak,
                    ssim2,
                    encoder,
                );
            }
        }
        Commands::Profiles { json } => {
            let profiles = all_profiles();
            if json {
                println!("{}", serde_json::to_string_pretty(profiles)?);
            } else {
                println!(
                    "{:<24} {:<10} {:<6} {:>6} {:>4} {:<6} LABEL",
                    "ID", "CATEGORY", "CODEC", "CAP", "QF", "SCAN"
                );
                for p in profiles {
                    let cap = p
                        .max_long_edge
                        .map(|v| format!("{}px", v))
                        .unwrap_or_else(|| "keep".to_string());
                    let scan = if p.progressive { "prog" } else { "base" };
                    println!(
                        "{:<24} {:<10} {:<6} {:>6} {:>4} {:<6} {}",
                        p.id,
                        p.category,
                        p.codec.extension(),
                        cap,
                        p.quality,
                        scan,
                        p.label
                    );
                }
            }
        }
    }

    Ok(())
}
