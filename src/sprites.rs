//! Pixel art for the cat. Every sprite is a list of text rows, one character
//! per pixel, drawn onto a GRID x GRID canvas anchored bottom-centre.
//! All sprites face right; the window flips them when walking left.

pub const GRID: usize = 32;
pub type Frame = [u32; GRID * GRID];

/// Palette. Colours are 0xAARRGGBB; alpha is always 0 or 255.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Coat {
    Ginger,
    Black,
}

fn color(c: u8, coat: Coat) -> u32 {
    use Coat::*;
    match (c, coat) {
        (b'k', Ginger) => 0xFF3B2314, // outline
        (b'o', Ginger) => 0xFFE8842C, // fur
        (b'd', Ginger) => 0xFFA8480F, // stripes, closed eyes
        (b'c', Ginger) => 0xFFFBE3B5, // belly, muzzle, paws
        (b'e', Ginger) => 0xFF1C1C1C, // eyes
        (b'k', Black) => 0xFF0C0C11,
        (b'o', Black) => 0xFF34343F,
        (b'd', Black) => 0xFF50505F,
        (b'c', Black) => 0xFF45454F,
        (b'e', Black) => 0xFFF2D93B,
        (b'p', _) => 0xFFF08CA0, // nose, ears, tongue
        (b'r', _) => 0xFFE0354B, // heart
        (b'b', _) => 0xFF6AA8FF, // sleepy z
        (b'y', _) => 0xFFFFD94A, // play-fight spark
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

// Front paw raised for a play-fight swat.
const LEGS_SWAT: &[&str] = &[
    "..kokokkkkkkkkkokokkkkk...",
    "..kokok.......kok.koock...",
    "..kckck.......kck..kkkk...",
    "..kkkkk.......kkk.........",
];

// Replacements for rows 4 and 5 of WALK_TOP while licking the other cat.
const LICK_EYES: &[&str] = &["kook...........koddooddok."];
const LICK_TONGUE: &[&str] = &["kok............kooccpccokp"];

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
const SPARK: &[&str] = &["y.y", ".y.", "y.y"];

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
    /// Licking the other cat: frame 0 has the tongue out.
    Lick(u8),
    /// Play-fight swat: frame 0 has the paw up and a spark.
    Swat(u8),
}

pub struct Sprites {
    coat: Coat,
    walk: [Frame; 4],
    sit: [Frame; 2],
    groom: [Frame; 2],
    sleep: [Frame; 2],
    lick: [Frame; 2],
    swat: Frame,
}

fn stamp(frame: &mut Frame, rows: &[&str], x0: i32, y0: i32, coat: Coat) {
    for (r, row) in rows.iter().enumerate() {
        for (c, ch) in row.bytes().enumerate() {
            let (x, y) = (x0 + c as i32, y0 + r as i32);
            let px = color(ch, coat);
            if px != 0 && x >= 0 && y >= 0 && (x as usize) < GRID && (y as usize) < GRID {
                frame[y as usize * GRID + x as usize] = px;
            }
        }
    }
}

/// Stack the parts vertically and anchor the result bottom-centre.
fn build(parts: &[&[&str]], coat: Coat) -> Frame {
    let rows: Vec<&str> = parts.iter().flat_map(|p| p.iter().copied()).collect();
    let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut frame = [0u32; GRID * GRID];
    stamp(
        &mut frame,
        &rows,
        (GRID as i32 - width as i32) / 2,
        GRID as i32 - rows.len() as i32,
        coat,
    );
    frame
}

impl Sprites {
    pub fn new(coat: Coat) -> Self {
        let b = |parts: &[&[&str]]| build(parts, coat);
        let stand = b(&[WALK_TOP, LEGS_STAND]);
        // The licking head is the walking head with the eyes shut.
        let lick_head = |muzzle: &'static [&'static str]| {
            b(&[&WALK_TOP[..4], LICK_EYES, muzzle, &WALK_TOP[6..], LEGS_STAND])
        };
        Sprites {
            coat,
            walk: [
                b(&[WALK_TOP, LEGS_SPREAD]),
                stand,
                b(&[WALK_TOP, LEGS_CLOSE]),
                stand,
            ],
            sit: [
                b(&[SIT_EARS, EYES_OPEN, MUZZLE, CHIN, SIT_BODY]),
                b(&[SIT_EARS, EYES_SHUT, MUZZLE, CHIN, SIT_BODY]),
            ],
            groom: [
                b(&[SIT_EARS, EYES_SHUT, MUZZLE, CHIN_LICK, SIT_BODY]),
                b(&[BLANK, SIT_EARS, EYES_SHUT, MUZZLE, CHIN_LICK, &SIT_BODY[1..]]),
            ],
            sleep: [
                b(&[SLEEP_EXHALE, SLEEP_BODY]),
                b(&[SLEEP_INHALE, SLEEP_BODY]),
            ],
            lick: [lick_head(LICK_TONGUE), lick_head(&WALK_TOP[5..6])],
            swat: b(&[WALK_TOP, LEGS_SWAT]),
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
            Pose::Lick(i) => (&self.lick[i as usize % 2], 22, 16),
            Pose::Swat(0) => (&self.swat, 22, 16),
            Pose::Swat(_) => (&self.walk[1], 22, 16),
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
            stamp(&mut out, ZED_SMALL, head_x, top - 5 - lift, self.coat);
            stamp(&mut out, ZED, head_x + 3, top - 11 - lift, self.coat);
        } else if heart {
            stamp(
                &mut out,
                HEART,
                (head_x - 3).clamp(0, GRID as i32 - 7),
                top - 7,
                self.coat,
            );
        }
        if pose == Pose::Swat(0) {
            // In front of the face, on the side the cat is looking.
            stamp(&mut out, SPARK, if flip { 1 } else { 28 }, top + 1, self.coat);
        }
        out
    }

    /// 32x32 tray icon: the ginger cat's face at 3x.
    pub fn icon() -> [u32; 32 * 32] {
        let mut out = [0u32; 32 * 32];
        for (r, row) in ICON_HEAD.iter().enumerate() {
            for (c, ch) in row.bytes().enumerate() {
                let px = color(ch, Coat::Ginger);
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
