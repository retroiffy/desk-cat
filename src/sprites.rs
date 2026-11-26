//! Pixel art for the cat. Every sprite is a list of text rows, one character
//! per pixel, drawn onto a GRID x GRID canvas anchored bottom-centre.
//! All sprites face right; the window flips them when walking left.

pub const GRID: usize = 32;
pub type Frame = [u32; GRID * GRID];

/// Palette. Colours are 0xAARRGGBB; alpha is always 0 or 255.
fn color(c: u8) -> u32 {
    match c {
        b'k' => 0xFF3B2314, // outline
        b'o' => 0xFFE8842C, // ginger
        b'd' => 0xFFA8480F, // stripes
        b'c' => 0xFFFBE3B5, // cream
        b'p' => 0xFFF08CA0, // pink
        b'e' => 0xFF1C1C1C, // eyes
        b'r' => 0xFFE0354B, // heart
        b'b' => 0xFF6AA8FF, // sleepy z
        _ => 0,
    }
}

// ---- standing / walking (26 wide) ----

const WALK_TOP: &[&str] = &[
    "................k......k..",
    "...............kok....kok.",
    "...............kopkkkkpok.",
    ".kk............kooooooook.",
    "kook...........koeooooeok.",
    "kok............kooccpccok.",
    "kok..kkkkkkkkkkkkocccock..",
    "kookkoodoodoodoookkkkkk...",
    ".kooooodoodoodooooook.....",
    "..koooodoodoodoooocck.....",
    "..kooooooooooooooocck.....",
    "..kooocccccccccooocck.....",
];

const LEGS_STAND: &[&str] = &[
    "..kokokkkkkkkkkokokkk.....",
    "..kokok.......kokok.......",
    "..kckck.......kckck.......",
    "..kkkkk.......kkkkk.......",
];

const LEGS_SPREAD: &[&str] = &[
    "..kokokkkkkkkkkokokkk.....",
    ".kok.kok.....kok.kok......",
    "kck...kck...kck...kck.....",
    "kkk...kkk...kkk...kkk.....",
];

const LEGS_CLOSE: &[&str] = &[
    "..kkokkkkkkkkkkkokkkk.....",
    "...kok.........kok........",
    "...kck.........kck........",
    "...kkk.........kkk........",
];

// ---- sitting (18 wide) ----

const BLANK: &[&str] = &[""];

const SIT_EARS: &[&str] = &[
    "...k......k.......",
    "..kok....kok......",
    "..kopkkkkpok......",
    "..kooooooook......",
];
const EYES_OPEN: &[&str] = &["..koeooooeok......"];
const EYES_SHUT: &[&str] = &["..koddooddok......"];
const MUZZLE: &[&str] = &["..kooccpccok......"];
const CHIN: &[&str] = &["...koccccok......."];
const CHIN_LICK: &[&str] = &["...kocppcok......."];

const SIT_BODY: &[&str] = &[
    ".koooccccoook.....",
    ".kodoccccodok..kk.",
    ".koooccccoook.kook",
    ".kodoccccodok.kok.",
    ".koooccccooooook..",
    ".kookcckkcckoook..",
    ".kkkkkkkkkkkkkkk..",
];

// ---- sleeping (26 wide) ----
// Curled-up loaf: head resting on the right, tail wrapped along the front.
// The two frames differ only in the top rows, so the back rises and falls.

const SLEEP_BODY: &[&str] = &[
    "..kkoodoodoodoookopkkkkpok",
    ".koodoodoodoodookooooooook",
    "kooodoodoodoooookoddooddok",
    "koooooooooooooookooccpccok",
    "kooooooooooooooookoccccok.",
    "koooooooooooooooookkkkkkok",
    "kooookdddddddddddddddddcck",
    ".kkkkkkkkkkkkkkkkkkkkkkkk.",
];

const SLEEP_EXHALE: &[&str] = &[
    ".................k......k.",
    "....kkkkkkkkkk..kok....kok",
];

const SLEEP_INHALE: &[&str] = &[
    "....kkkkkkkkkk...k......k.",
    "...kooooooooook.kok....kok",
];

// ---- overlays ----

const HEART: &[&str] = &[
    ".rr.rr.",
    "rrrrrrr",
    "rrrrrrr",
    ".rrrrr.",
    "..rrr..",
    "...r...",
];

const ZED: &[&str] = &["bbbb", "..b.", ".b..", "bbbb"];
const ZED_SMALL: &[&str] = &["bbb", ".b.", "bbb"];

const ICON_HEAD: &[&str] = &[
    ".k......k.",
    "kok....kok",
    "kopkkkkpok",
    "kooooooook",
    "koeooooeok",
    "kooccpccok",
    ".koccccok.",
    "..kkkkkk..",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    Walk(u8),
    Sit { blink: bool },
    Groom(u8),
    Sleep(u8),
    Air,
}

pub struct Sprites {
    walk: [Frame; 4],
    sit: [Frame; 2],
    groom: [Frame; 2],
    sleep: [Frame; 2],
}

fn stamp(frame: &mut Frame, rows: &[&str], x0: i32, y0: i32) {
    for (r, row) in rows.iter().enumerate() {
        for (c, ch) in row.bytes().enumerate() {
            let (x, y) = (x0 + c as i32, y0 + r as i32);
            let px = color(ch);
            if px != 0 && x >= 0 && y >= 0 && (x as usize) < GRID && (y as usize) < GRID {
                frame[y as usize * GRID + x as usize] = px;
            }
        }
    }
}

/// Stack the parts vertically and anchor the result bottom-centre.
fn build(parts: &[&[&str]]) -> Frame {
    let rows: Vec<&str> = parts.iter().flat_map(|p| p.iter().copied()).collect();
    let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut frame = [0u32; GRID * GRID];
    stamp(
        &mut frame,
        &rows,
        (GRID as i32 - width as i32) / 2,
        GRID as i32 - rows.len() as i32,
    );
    frame
}

impl Sprites {
    pub fn new() -> Self {
        let stand = build(&[WALK_TOP, LEGS_STAND]);
        Sprites {
            walk: [
                build(&[WALK_TOP, LEGS_SPREAD]),
                stand,
                build(&[WALK_TOP, LEGS_CLOSE]),
                stand,
            ],
            sit: [
                build(&[SIT_EARS, EYES_OPEN, MUZZLE, CHIN, SIT_BODY]),
                build(&[SIT_EARS, EYES_SHUT, MUZZLE, CHIN, SIT_BODY]),
            ],
            groom: [
                build(&[SIT_EARS, EYES_SHUT, MUZZLE, CHIN_LICK, SIT_BODY]),
                build(&[BLANK, SIT_EARS, EYES_SHUT, MUZZLE, CHIN_LICK, &SIT_BODY[1..]]),
            ],
            sleep: [
                build(&[SLEEP_EXHALE, SLEEP_BODY]),
                build(&[SLEEP_INHALE, SLEEP_BODY]),
            ],
        }
    }

    /// Final canvas for one pose, including the heart and sleep bubbles.
    pub fn compose(&self, pose: Pose, flip: bool, heart: bool) -> Frame {
        // (frame, x of head centre when facing right, y of the sprite's top row)
        let (src, head_x, top) = match pose {
            Pose::Walk(i) => (&self.walk[i as usize % 4], 22, 16),
            Pose::Air => (&self.walk[0], 22, 16),
            Pose::Sit { blink } => (&self.sit[blink as usize], 13, 18),
            Pose::Groom(i) => (&self.groom[i as usize % 2], 13, 18),
            Pose::Sleep(i) => (&self.sleep[i as usize % 2], 23, 22),
        };
        let mut out = *src;
        if flip {
            for row in out.chunks_mut(GRID) {
                row.reverse();
            }
        }
        let head_x = if flip { GRID as i32 - 1 - head_x } else { head_x };

        if let Pose::Sleep(i) = pose {
            let lift = i as i32 * 2;
            stamp(&mut out, ZED_SMALL, head_x, top - 5 - lift);
            stamp(&mut out, ZED, head_x + 3, top - 11 - lift);
        } else if heart {
            stamp(&mut out, HEART, (head_x - 3).clamp(0, GRID as i32 - 7), top - 7);
        }
        out
    }

    /// 32x32 tray icon: the cat's face at 3x.
    pub fn icon() -> [u32; 32 * 32] {
        let mut out = [0u32; 32 * 32];
        for (r, row) in ICON_HEAD.iter().enumerate() {
            for (c, ch) in row.bytes().enumerate() {
                let px = color(ch);
                for dy in 0..3 {
                    for dx in 0..3 {
                        out[(4 + r * 3 + dy) * 32 + 1 + c * 3 + dx] = px;
                    }
                }
            }
        }
        out
    }
}
