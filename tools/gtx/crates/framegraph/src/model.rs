//! The capture model every input format is turned into.
use serde_json::{json, Value};

#[derive(Default, Debug, Clone, PartialEq)]
pub struct Target {
    pub w: u32,
    pub h: u32,
    pub fmt: String,
}

impl Target {
    pub fn label(&self) -> String {
        if self.w == 0 {
            "-".into()
        } else {
            format!("{}x{}/{}", self.w, self.h, self.fmt)
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct Cb {
    pub slot: i64,
    pub size: u64,
    pub owner: String,
    pub hash: String,
}

#[derive(Default, Debug, Clone)]
pub struct Pass {
    pub index: usize,
    pub name: String,
    pub rts: u32,
    pub target: Target,
    pub depth: Option<Target>,
    pub draws: u32,
    pub dispatches: u32,
    pub clears: u32,
    pub vs: String,
    pub ps: String,
    pub nps: u32,
    /// Viewport/draw lines the capture kept (a few per pass).
    pub details: Vec<String>,
    pub cbs: Vec<Cb>,
}

#[derive(Default, Debug, Clone)]
pub struct Frame {
    pub frame: i64,
    /// Pass and draw totals the capture's own header line claimed, when it had one.
    pub claimed_passes: Option<usize>,
    pub claimed_draws: Option<u32>,
    pub passes: Vec<Pass>,
}

impl Frame {
    pub fn draws(&self) -> u32 {
        self.passes.iter().map(|p| p.draws).sum()
    }
}

/// One render-target dump line (`rt N: WxH format F ...`).
#[derive(Default, Debug, Clone)]
pub struct Dump {
    pub index: u32,
    pub w: u32,
    pub h: u32,
    pub fmt: String,
    pub samples: u32,
    pub percent_not_black: f64,
    pub max: String,
    pub file: String,
}

/// FFXII_CBSCAN totals: which constant-buffer sizes carry which known values.
#[derive(Default, Debug, Clone)]
pub struct CbScan {
    pub frames: u64,
    pub uploads: Vec<(u64, u64)>,
    /// bind flags, size, offset, kind, count
    pub hits: Vec<(u32, u64, u64, String, u64)>,
}

#[derive(Default, Debug, Clone)]
pub struct Capture {
    pub frames: Vec<Frame>,
    pub dumps: Vec<Dump>,
    pub cbscan: CbScan,
    pub sources: Vec<String>,
}

pub fn dxgi_name(f: u32) -> String {
    let n = match f {
        2 => "R32G32B32A32_FLOAT",
        10 => "R16G16B16A16_FLOAT",
        16 => "R32G32_FLOAT",
        24 => "R10G10B10A2_UNORM",
        26 => "R11G11B10_FLOAT",
        28 => "R8G8B8A8_UNORM",
        29 => "R8G8B8A8_UNORM_SRGB",
        39 => "R32_TYPELESS",
        40 => "D32_FLOAT",
        41 => "R32_FLOAT",
        44 => "R24G8_TYPELESS",
        45 => "D24_UNORM_S8_UINT",
        49 => "R8G8_UNORM",
        54 => "R16_FLOAT",
        61 => "R8_UNORM",
        87 => "B8G8R8A8_UNORM",
        _ => return f.to_string(),
    };
    n.to_string()
}

pub fn target_json(t: &Target) -> Value {
    json!({"w": t.w, "h": t.h, "format": t.fmt})
}
