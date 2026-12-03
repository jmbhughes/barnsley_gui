//! Movies: morph the start transforms into the end transforms, preview the result, and save it as a GIF.

use barnsley::animation::{encode_gif, AnimationSequence};
use barnsley::ifs::IFS;
use barnsley::image::Image;
use egui::{ColorImage, TextureHandle, TextureOptions};
use image::RgbImage;

/// What to do once every frame has been drawn.
#[derive(Clone, Copy, PartialEq)]
pub enum AfterRender {
    Play,
    Save,
}

/// Everything a movie depends on. If any of it changes, the frames have to be drawn again.
#[derive(Clone, PartialEq)]
pub struct MovieInputs {
    pub start: String,
    pub end: String,
    pub width: usize,
    pub height: usize,
    pub num_points: usize,
    pub num_iterations: usize,
    pub num_frames: usize,
    pub size: usize,
}

/// A movie being drawn one frame at a time, so the page stays responsive.
struct RenderJob {
    sequence: AnimationSequence,
    inputs: MovieInputs,
    next_frame: usize,
    after: AfterRender,
}

pub struct Movie {
    /// How many frames go from start to end.
    pub num_frames: usize,
    /// Frames per second when playing and in the saved GIF.
    pub fps: f32,
    /// Length of the longest side of the movie, in pixels.
    pub size: usize,
    /// Play back to the start after reaching the end, so the movie loops smoothly.
    pub boomerang: bool,
    frames: Vec<RgbImage>,
    textures: Vec<TextureHandle>,
    /// The inputs the current frames were drawn from.
    drawn_from: Option<MovieInputs>,
    job: Option<RenderJob>,
    playing_since: Option<f64>,
    /// A GIF waiting to be handed to the save dialog.
    pub gif_to_save: Option<Vec<u8>>,
}

impl Default for Movie {
    fn default() -> Self {
        Self {
            num_frames: 30,
            fps: 15.0,
            size: if cfg!(target_arch = "wasm32") {
                300
            } else {
                512
            },
            boomerang: true,
            frames: vec![],
            textures: vec![],
            drawn_from: None,
            job: None,
            playing_since: None,
            gif_to_save: None,
        }
    }
}

/// The movie's frame size: the still's shape, scaled so its longest side is `size`.
fn frame_size(inputs: &MovieInputs) -> (usize, usize) {
    let longest = inputs.width.max(inputs.height).max(1) as f32;
    let scale = inputs.size as f32 / longest;
    let w = ((inputs.width as f32 * scale).round() as usize).max(1);
    let h = ((inputs.height as f32 * scale).round() as usize).max(1);
    (w, h)
}

impl Movie {
    pub fn is_playing(&self) -> bool {
        self.playing_since.is_some()
    }

    /// (frames drawn, frames total) while rendering.
    pub fn progress(&self) -> Option<(usize, usize)> {
        self.job
            .as_ref()
            .map(|job| (job.next_frame, job.inputs.num_frames))
    }

    pub fn stop(&mut self) {
        self.playing_since = None;
        self.job = None;
    }

    /// Play or save the movie, drawing the frames first unless they are already up to date.
    pub fn request(
        &mut self,
        start: &IFS,
        end: &IFS,
        inputs: MovieInputs,
        after: AfterRender,
        now: f64,
    ) {
        self.playing_since = None;
        if self.drawn_from.as_ref() == Some(&inputs) {
            self.finish(after, now);
            return;
        }
        self.frames.clear();
        self.textures.clear();
        self.drawn_from = None;
        self.job = Some(RenderJob {
            sequence: AnimationSequence {
                ifs_vec: vec![start.clone(), end.clone()],
                step_counts: vec![inputs.num_frames.saturating_sub(1).max(1)],
            },
            inputs,
            next_frame: 0,
            after,
        });
    }

    /// Draw the next frame, if a movie is being drawn. Call once per screen update.
    pub fn tick(&mut self, ctx: &egui::Context) {
        let Some(job) = self.job.as_mut() else {
            return;
        };
        let (w, h) = frame_size(&job.inputs);
        let step = job.next_frame;
        let mut image = Image::new(w, h);
        job.sequence.ifs_at_step(step).evaluate(
            &mut image,
            job.inputs.num_points,
            job.inputs.num_iterations,
        );
        let scale = 1.max((job.inputs.num_points * job.inputs.num_iterations) / (w * h));
        let frame = image.to_rgb_image(scale);
        let color_image = ColorImage::from_rgb(
            [frame.width() as usize, frame.height() as usize],
            frame.as_raw(),
        );
        self.textures.push(ctx.load_texture(
            format!("movie-frame-{step}"),
            color_image,
            TextureOptions::LINEAR,
        ));
        self.frames.push(frame);
        job.next_frame += 1;

        if job.next_frame >= job.inputs.num_frames {
            let job = self.job.take().unwrap();
            self.drawn_from = Some(job.inputs);
            self.finish(job.after, ctx.input(|i| i.time));
        }
        ctx.request_repaint();
    }

    fn finish(&mut self, after: AfterRender, now: f64) {
        match after {
            AfterRender::Play => self.playing_since = Some(now),
            AfterRender::Save => {
                let frames: Vec<RgbImage> = self
                    .frame_order()
                    .into_iter()
                    .map(|i| self.frames[i].clone())
                    .collect();
                if let Ok(bytes) = encode_gif(&frames, self.fps) {
                    self.gif_to_save = Some(bytes);
                }
            }
        }
    }

    /// The order frames are shown in: start to end, then back again when `boomerang` is on.
    fn frame_order(&self) -> Vec<usize> {
        let n = self.frames.len();
        let mut order: Vec<usize> = (0..n).collect();
        if self.boomerang && n > 2 {
            order.extend((1..n - 1).rev());
        }
        order
    }

    /// The frame to show right now while playing.
    pub fn current_texture(&self, now: f64) -> Option<&TextureHandle> {
        let since = self.playing_since?;
        let order = self.frame_order();
        if order.is_empty() {
            return None;
        }
        let index = (((now - since) * self.fps as f64) as usize) % order.len();
        self.textures.get(order[index])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(width: usize, height: usize, size: usize) -> MovieInputs {
        MovieInputs {
            start: String::new(),
            end: String::new(),
            width,
            height,
            num_points: 10,
            num_iterations: 10,
            num_frames: 5,
            size,
        }
    }

    #[test]
    fn frame_size_keeps_shape() {
        assert_eq!(frame_size(&inputs(1024, 1024, 256)), (256, 256));
        assert_eq!(frame_size(&inputs(1000, 500, 200)), (200, 100));
        assert_eq!(frame_size(&inputs(1, 4000, 10)), (1, 10));
    }

    #[test]
    fn boomerang_order() {
        let mut movie = Movie {
            frames: vec![RgbImage::new(1, 1); 4],
            boomerang: false,
            ..Default::default()
        };
        assert_eq!(movie.frame_order(), vec![0, 1, 2, 3]);
        movie.boomerang = true;
        assert_eq!(movie.frame_order(), vec![0, 1, 2, 3, 2, 1]);
    }
}
