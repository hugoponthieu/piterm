use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    cell::RefCell,
    collections::HashSet,
    fs::File,
    hash::Hash,
    io::{self, Read, Write},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default)]
struct Pixel {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

impl From<[u8; 4]> for Pixel {
    fn from(value: [u8; 4]) -> Self {
        Self {
            r: value[0],
            g: value[1],
            b: value[2],
            a: value[3],
        }
    }
}

impl From<Pixel> for [u8; 4] {
    fn from(value: Pixel) -> Self {
        [value.r, value.g, value.b, value.a]
    }
}

#[derive(Clone, Debug)]
struct Row(Vec<Pixel>);

impl Row {
    fn new(size: usize) -> Self {
        Self(vec![Pixel::default(); size])
    }

    fn from_rgba(bytes: &[u8]) -> Self {
        Self(
            bytes
                .chunks_exact(4)
                .map(|chunk| Pixel::from([chunk[0], chunk[1], chunk[2], chunk[3]]))
                .collect(),
        )
    }

    fn as_rgba(&self) -> Vec<u8> {
        self.0.iter().copied().flat_map(<[u8; 4]>::from).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Position {
    x: usize,
    y: usize,
}

impl Hash for Position {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.x.hash(state);
        self.y.hash(state);
    }
}

trait Element {
    fn position(&self) -> Position;
    fn frame(&self) -> Frame;
}

trait Rectangle {
    fn left(&self) -> usize;
    fn right(&self) -> usize;
    fn top(&self) -> usize;
    fn bot(&self) -> usize;
    fn intersect(&self, other: impl Rectangle) -> bool {
        self.left() < other.right()
            && self.right() > other.left()
            && self.top() < other.bot()
            && self.bot() > other.top()
    }
}

#[derive(Clone, Debug)]
struct Frame {
    width: usize,
    height: usize,
    rows: Vec<Row>,
}

impl Frame {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            rows: vec![Row::new(width); height],
        }
    }

    fn from_rgba(width: usize, height: usize, bytes: &[u8]) -> Self {
        let row_len = width * 4;
        let rows = bytes
            .chunks_exact(row_len)
            .map(Row::from_rgba)
            .collect::<Vec<_>>();

        Self {
            width,
            height,
            rows,
        }
    }

    fn into_rgba(&self) -> Vec<u8> {
        self.rows.iter().flat_map(Row::as_rgba).collect()
    }
}

#[derive(Eq, PartialEq, Clone, Copy, Debug)]
struct Bullet {
    position: Position,
    // If the bullet take a wall it is not live anymore
    pub live: bool,
}

impl Hash for Bullet {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.position.hash(state);
    }
}

impl Element for Bullet {
    fn position(&self) -> Position {
        self.position
    }

    fn frame(&self) -> Frame {
        let mut frame = Frame::new(Self::WIDTH, Self::HEIGHT);
        for row in &mut frame.rows {
            for pixel in &mut row.0 {
                pixel.r = 255;
                pixel.g = 0;
                pixel.b = 0;
                pixel.a = 255;
            }
        }
        frame
    }
}

impl Bullet {
    const WIDTH: usize = 10;
    const HEIGHT: usize = 10;
    const STEP: usize = 5;

    pub fn new(x: usize, y: usize) -> Self {
        Self {
            position: Position { x, y },
            live: true,
        }
    }

    pub fn tick(&mut self, walls: &[Wall]) {
        self.position.x += Self::STEP;
        if walls.iter().any(|wall| wall.intersect(*self)) {
            self.live = false
        }
    }
}

impl Rectangle for Bullet {
    fn left(&self) -> usize {
        self.position.x
    }

    fn right(&self) -> usize {
        self.position.x + Self::WIDTH
    }

    fn top(&self) -> usize {
        self.position.y
    }

    fn bot(&self) -> usize {
        self.position.y + Self::HEIGHT
    }
}

#[derive(Default)]
pub struct Bullets(HashSet<Bullet>);

impl Bullets {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tick(&mut self, walls: Vec<Wall>) {
        let mut updated_bullet: HashSet<Bullet> = HashSet::new();
        for mut bullet in self.0.drain() {
            bullet.tick(&walls);
            if bullet.live {
                updated_bullet.insert(bullet);
            }
        }
        self.0 = updated_bullet;
    }

    pub fn insert(&mut self, x: usize, y: usize) {
        self.0.insert(Bullet::new(x, y));
    }

    pub fn iter(&self) -> std::collections::hash_set::Iter<'_, Bullet> {
        self.0.iter()
    }
}

#[derive(Clone)]
struct Player {
    position: Position,
}

impl Player {
    const WIDTH: usize = 50;
    const HEIGHT: usize = 50;
    const STEP: usize = 10;

    pub fn new(x: usize, y: usize) -> Self {
        Self {
            position: Position { x, y },
        }
    }

    fn move_by(
        &mut self,
        action: PlayerAction,
        map_width: usize,
        map_height: usize,
        walls: &[Wall],
    ) {
        let max_x = map_width.saturating_sub(Self::WIDTH);
        let max_y = map_height.saturating_sub(Self::HEIGHT);

        let mut new_position = self.position.clone();

        match action {
            PlayerAction::MoveUp => {
                new_position.y = self.position.y.saturating_sub(Self::STEP);
            }
            PlayerAction::MoveDown => {
                new_position.y = self.position.y.saturating_add(Self::STEP).min(max_y);
            }
            PlayerAction::MoveLeft => {
                new_position.x = self.position.x.saturating_sub(Self::STEP);
            }
            PlayerAction::MoveRight => {
                new_position.x = self.position.x.saturating_add(Self::STEP).min(max_x);
            }
            PlayerAction::Quit | PlayerAction::None => {}
        }

        let mock_player = Player::new(new_position.x, new_position.y);

        if !walls.iter().any(|wall| wall.intersect(mock_player.clone())) {
            self.position = new_position
        }
    }
}

impl Element for Player {
    fn position(&self) -> Position {
        self.position
    }

    fn frame(&self) -> Frame {
        let mut frame = Frame::new(Self::WIDTH, Self::HEIGHT);
        for row in &mut frame.rows {
            for pixel in &mut row.0 {
                pixel.r = 0;
                pixel.g = 0;
                pixel.b = 0;
                pixel.a = 255;
            }
        }
        frame
    }
}

impl Rectangle for Player {
    fn left(&self) -> usize {
        self.position.x
    }

    fn right(&self) -> usize {
        self.position.x + Self::WIDTH
    }

    fn top(&self) -> usize {
        self.position.y
    }

    fn bot(&self) -> usize {
        self.position.y + Self::HEIGHT
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PlayerAction {
    MoveUp,
    MoveDown,
    MoveLeft,
    MoveRight,
    Quit,
    None,
}

struct InputReader {
    tty: File,
}

impl InputReader {
    fn new() -> io::Result<Self> {
        Ok(Self {
            tty: File::open("/dev/tty")?,
        })
    }

    fn read_action(&mut self) -> io::Result<PlayerAction> {
        let mut byte = [0u8; 1];
        match self.tty.read_exact(&mut byte) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => {
                return Ok(PlayerAction::Quit);
            }
            Err(err) => return Err(err),
        }

        match byte[0] {
            b'w' => Ok(PlayerAction::MoveUp),
            b's' => Ok(PlayerAction::MoveDown),
            b'a' => Ok(PlayerAction::MoveLeft),
            b'd' => Ok(PlayerAction::MoveRight),
            b'q' | 0x03 => Ok(PlayerAction::Quit),
            _ => Ok(PlayerAction::None),
        }
    }
}

pub trait ActionPusher {
    fn push(&self, action: PlayerAction);
}

struct Map {
    frame: RefCell<Frame>,
}

impl Map {
    pub fn new(width: usize, height: usize) -> Self {
        let frame = Frame::new(width, height);
        let mut map = Self {
            frame: RefCell::new(frame),
        };
        map.clear();
        map
    }

    pub fn clear(&mut self) {
        let frame = self.frame.get_mut();
        for row in &mut frame.rows {
            for pixel in &mut row.0 {
                pixel.r = 255;
                pixel.g = 255;
                pixel.b = 255;
                pixel.a = 255;
            }
        }
    }

    pub fn frame(&self) -> Frame {
        self.frame.borrow().clone()
    }

    pub fn place_element(&self, element: impl Element) {
        let position = element.position();
        let frame = element.frame();
        let mut map_frame = self.frame.borrow_mut();

        for (source_y, row) in frame.rows.iter().enumerate() {
            let target_y = position.y + source_y;
            if target_y >= map_frame.height {
                break;
            }

            for (source_x, pixel) in row.0.iter().copied().enumerate() {
                let target_x = position.x + source_x;
                if target_x >= map_frame.width {
                    break;
                }

                map_frame.rows[target_y].0[target_x] = pixel;
            }
        }
    }
}
#[derive(Clone)]
struct Wall {
    top_left_corner: Position,
    bot_right_corner: Position,
}

impl Rectangle for Wall {
    fn left(&self) -> usize {
        self.top_left_corner.x
    }

    fn right(&self) -> usize {
        self.bot_right_corner.x
    }

    fn top(&self) -> usize {
        self.top_left_corner.y
    }

    fn bot(&self) -> usize {
        self.bot_right_corner.y
    }
}

impl Element for Wall {
    fn position(&self) -> Position {
        self.top_left_corner
    }

    fn frame(&self) -> Frame {
        let width = self
            .bot_right_corner
            .x
            .saturating_sub(self.top_left_corner.x);
        let height = self
            .bot_right_corner
            .y
            .saturating_sub(self.top_left_corner.y);
        let mut frame = Frame::new(width, height);

        for row in &mut frame.rows {
            for pixel in &mut row.0 {
                pixel.r = 0;
                pixel.g = 0;
                pixel.b = 255;
                pixel.a = 255;
            }
        }

        frame
    }
}

fn main() -> io::Result<()> {
    let map_width = 512;
    let map_height = 512;
    let walls = vec![
        Wall {
            top_left_corner: Position { x: 120, y: 120 },
            bot_right_corner: Position { x: 260, y: 160 },
        },
        Wall {
            top_left_corner: Position { x: 300, y: 150 },
            bot_right_corner: Position { x: 340, y: 260 },
        },
    ];
    let mut map = Map::new(map_width, map_height);
    let _raw_mode = RawModeGuard::new()?;
    let mut input = InputReader::new()?;
    let mut player = Player::new(0, 0);
    let mut bullets = Bullets::new();
    bullets.insert(50, 50);
    bullets.insert(45, 45);

    loop {
        map.clear();
        map.place_element(player.clone());
        bullets.iter().for_each(|bullet| {
            map.place_element(*bullet);
        });

        walls
            .iter()
            .for_each(|wall| map.place_element(wall.clone()));
        render_frame(&map.frame())?;

        let action = input.read_action()?;
        if action == PlayerAction::Quit {
            break;
        }

        player.move_by(action, map_width, map_height, &walls);
        bullets.tick(walls.clone());
    }

    // match args.as_slice() {
    //     [] => {
    //         return Err(io::Error::new(
    //             io::ErrorKind::InvalidInput,
    //             "usage: piterm <media-path> | piterm <image-a> <image-b>",
    //         ));
    //     }
    //     [left, right] => {
    //         cycle_images([Path::new(left), Path::new(right)])?;
    //     }
    //     [path] => {
    //         let path = Path::new(path);
    //         if is_mp4_path(path) {
    //             play_video(path)?;
    //         } else {
    //             let (width, height, rgba) = load_rgba(path).map_err(|err| {
    //                 io::Error::other(format!("failed to load image {}: {err}", path.display()))
    //             })?;
    //             let frame = Frame::from_rgba(width as usize, height as usize, &rgba);
    //             render_frame(&frame)?;
    //         }
    //     }
    //     _ => {
    //         return Err(io::Error::new(
    //             io::ErrorKind::InvalidInput,
    //             "usage: piterm <media-path> | piterm <image-a> <image-b>",
    //         ));
    //     }
    // }
    //
    // Move to the next line so your shell prompt doesn't land on top of the image.
    println!();
    Ok(())
}

fn is_mp4_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
}

fn render_frame(frame: &Frame) -> io::Result<()> {
    let rgba = frame.into_rgba();
    send_kitty_rgba(frame.width, frame.height, &rgba)
}

fn cycle_images(paths: [&Path; 2]) -> io::Result<()> {
    let frames = paths
        .iter()
        .map(|path| {
            if is_mp4_path(path) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "interactive mode only supports still images",
                ));
            }

            let (width, height, rgba) = load_rgba(path).map_err(|err| {
                io::Error::other(format!("failed to load image {}: {err}", path.display()))
            })?;
            Ok(Frame::from_rgba(width as usize, height as usize, &rgba))
        })
        .collect::<io::Result<Vec<_>>>()?;

    let _raw_mode = RawModeGuard::new()?;
    let mut current = 0usize;
    render_frame(&frames[current])?;

    let mut input = File::open("/dev/tty")?;
    let mut byte = [0u8; 1];

    loop {
        input.read_exact(&mut byte)?;
        match byte[0] {
            b' ' => {
                current = (current + 1) % frames.len();
                render_frame(&frames[current])?;
            }
            0x03 => break,
            b'q' => break,
            _ => {}
        }
    }

    Ok(())
}

fn load_rgba(path: impl AsRef<Path>) -> image::ImageResult<(u32, u32, Vec<u8>)> {
    let rgba = image::open(path)?.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok((width, height, rgba.into_raw()))
}

fn play_video(path: &Path) -> io::Result<()> {
    let video = probe_video(path)?;
    let frame_size = video
        .width
        .checked_mul(video.height)
        .and_then(|size| size.checked_mul(4))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "video frame size overflow"))?;

    let mut child = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-i",
            path.to_str()
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "non-utf8 path"))?,
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-vsync",
            "0",
            "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;

    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("failed to capture ffmpeg stdout"))?;
    let mut playback = PlaybackClock::new(video.frame_duration);
    let mut rgba = vec![0; frame_size];

    loop {
        match stdout.read_exact(&mut rgba) {
            Ok(()) => {
                playback.wait();
                let frame = Frame::from_rgba(video.width, video.height, &rgba);
                render_frame(&frame)?;
            }
            Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(err) => return Err(err),
        }
    }

    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "ffmpeg exited with status {status}"
        )))
    }
}

struct PlaybackClock {
    frame_duration: Duration,
    next_deadline: Option<Instant>,
}

impl PlaybackClock {
    fn new(frame_duration: Duration) -> Self {
        Self {
            frame_duration,
            next_deadline: None,
        }
    }

    fn wait(&mut self) {
        let deadline = self.next_deadline.get_or_insert_with(Instant::now);
        sleep_until(*deadline);
        *deadline += self.frame_duration;
    }
}

fn sleep_until(deadline: Instant) {
    if let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        thread::sleep(remaining);
    }
}

struct VideoInfo {
    width: usize,
    height: usize,
    frame_duration: Duration,
}

fn probe_video(path: &Path) -> io::Result<VideoInfo> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,avg_frame_rate,r_frame_rate",
            "-of",
            "default=nokey=0:noprint_wrappers=1",
            path.to_str()
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "non-utf8 path"))?,
        ])
        .output()?;

    if !output.status.success() {
        return Err(io::Error::other(format!(
            "ffprobe failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }

    let stdout = String::from_utf8(output.stdout)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "ffprobe output was not utf-8"))?;

    let mut width = None;
    let mut height = None;
    let mut avg_frame_rate = None;
    let mut raw_frame_rate = None;

    for line in stdout.lines() {
        if let Some(value) = line.strip_prefix("width=") {
            width = value.parse::<usize>().ok();
        } else if let Some(value) = line.strip_prefix("height=") {
            height = value.parse::<usize>().ok();
        } else if let Some(value) = line.strip_prefix("avg_frame_rate=") {
            avg_frame_rate = Some(value.to_owned());
        } else if let Some(value) = line.strip_prefix("r_frame_rate=") {
            raw_frame_rate = Some(value.to_owned());
        }
    }

    let width =
        width.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing video width"))?;
    let height =
        height.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing video height"))?;
    let frame_duration = avg_frame_rate
        .as_deref()
        .and_then(parse_frame_duration)
        .or_else(|| raw_frame_rate.as_deref().and_then(parse_frame_duration))
        .unwrap_or_else(|| Duration::from_secs_f64(1.0 / 30.0));

    Ok(VideoInfo {
        width,
        height,
        frame_duration,
    })
}

fn parse_frame_duration(rate: &str) -> Option<Duration> {
    let (numerator, denominator) = rate.split_once('/')?;
    let numerator = numerator.parse::<f64>().ok()?;
    let denominator = denominator.parse::<f64>().ok()?;
    if numerator <= 0.0 || denominator <= 0.0 {
        return None;
    }

    Some(Duration::from_secs_f64(denominator / numerator))
}

struct RawModeGuard {
    saved_state: String,
}

impl RawModeGuard {
    fn new() -> io::Result<Self> {
        let saved_state = stty_stdout(&["-g"])?;
        stty(&["raw", "-echo"])?;
        Ok(Self {
            saved_state: saved_state.trim().to_owned(),
        })
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = stty(&[self.saved_state.as_str()]);
    }
}

/// `stty` targets whatever terminal is on its stdin. Wiring `/dev/tty` in
/// explicitly keeps this working when our own stdin is redirected, and avoids
/// the `-F` (GNU) / `-f` (BSD) flag split.
fn stty_command(args: &[&str]) -> io::Result<Command> {
    let mut command = Command::new("stty");
    command.args(args).stdin(File::open("/dev/tty")?);
    Ok(command)
}

fn stty_stdout(args: &[&str]) -> io::Result<String> {
    let output = stty_command(args)?.output()?;
    if output.status.success() {
        String::from_utf8(output.stdout)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "stty output was not utf-8"))
    } else {
        Err(io::Error::other(format!(
            "stty failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

fn stty(args: &[&str]) -> io::Result<()> {
    let status = stty_command(args)?.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "stty exited with status {status}"
        )))
    }
}

fn send_kitty_rgba(width: usize, height: usize, rgba: &[u8]) -> io::Result<()> {
    let mut out = io::stdout().lock();

    // Kitty expects base64 for direct transmission.
    let encoded = STANDARD.encode(rgba);

    // Kitty docs say direct-transmitted chunks should be <= 4096 bytes,
    // and all but the last should have length divisible by 4.
    let chunk_size = 4096;

    write!(out, "\x1b[H")?;

    if encoded.len() <= chunk_size {
        // Single-chunk transmit-and-display
        write!(
            out,
            "\x1b_Ga=T,f=32,s={},v={},C=1,m=0;{}\x1b\\",
            width, height, encoded
        )?;
    } else {
        // Multi-chunk transmit-and-display
        let mut first = true;
        let mut start = 0usize;

        while start < encoded.len() {
            let remaining = encoded.len() - start;
            let is_last = remaining <= chunk_size;

            let end = if is_last {
                encoded.len()
            } else {
                start + chunk_size
            };

            let chunk = &encoded[start..end];
            if first {
                write!(
                    out,
                    "\x1b_Ga=T,f=32,s={},v={},C=1,m={};{}\x1b\\",
                    width,
                    height,
                    if is_last { 0 } else { 1 },
                    chunk
                )?;
                first = false;
            } else {
                write!(
                    out,
                    "\x1b_Gm={};{}\x1b\\",
                    if is_last { 0 } else { 1 },
                    chunk
                )?;
            }

            start = end;
        }
    }

    out.flush()
}
