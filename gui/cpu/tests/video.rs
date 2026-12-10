use std::time::Duration;

use blit::{FrameInfo, LogicalRect, Paint, Size, Tree, Ui, input::Input};
use blit_cpu::{Renderer, VecBuffer, Xrgb8888};
use blit_gui::{
    Context,
    image::{Image, ImageData, ImageFit, ImageFormat, ImagePixels},
    text::TextSystem,
    video::{Video, VideoHandle, VideoMode},
};

/// a renderer that shows overlay video on its own, like a browser host
struct Host {
    renderer: Renderer<VecBuffer<Xrgb8888>>,
    overlays: bool,
    placed: Vec<(LogicalRect, ImageFit, VideoMode)>,
}

impl blit::Context for Host {
    type Scalar = f32;
}

impl blit::HasFrameStore for Host {
    fn store(&self) -> &blit::FrameStore {
        self.renderer.store()
    }

    fn store_mut(&mut self) -> blit::FrameStoreMut<'_> {
        self.renderer.store_mut()
    }
}

impl Paint<Image> for Host {
    fn paint(&mut self, area: LogicalRect, image: &Image) {
        self.renderer.paint(area, image);
    }
}

impl Context for Host {
    fn text(&mut self) -> &mut dyn TextSystem {
        self.renderer.text()
    }

    fn place_video(&mut self, _: &VideoHandle, area: LogicalRect, fit: ImageFit, mode: VideoMode) -> bool {
        self.placed.push((area, fit, mode));
        self.overlays && mode == VideoMode::Overlay
    }
}

fn host(overlays: bool) -> Host {
    let mut renderer = Renderer::new(
        VecBuffer::<Xrgb8888>::new(40, 20),
        Box::new(blit_text_parley::Backend::new(blit_text_parley::parley::FontContext {
            collection: blit_text_parley::parley::fontique::Collection::new(
                blit_text_parley::parley::fontique::CollectionOptions {
                    shared: false,
                    system_fonts: false,
                },
            ),
            source_cache: Default::default(),
        })),
        Default::default(),
    );
    renderer.set_scale(1.0);
    Host {
        renderer,
        overlays,
        placed: Vec::new(),
    }
}

fn red_video(host: &mut Host, width: u32, height: u32) -> VideoHandle {
    let pixels = [255u8, 0, 0, 255].repeat((width * height) as usize);
    let image = host.renderer.create_image(ImageData::new(
        ImagePixels::Owned(pixels.into()),
        ImageFormat::Rgba8Premultiplied,
        width,
        height,
    ));
    VideoHandle::new(image)
}

/// builds, paints and renders one frame of `video` in a 40 by 20 area
fn frame(host: &mut Host, tree: &mut Tree<Host>, video: Video) -> u32 {
    host.placed.clear();
    host.renderer.reset_frame();
    let info = FrameInfo::new(Size::new(40.0, 20.0));
    tree.build(host, info, Duration::ZERO, Input::None, |mut ui: Ui<'_, Host>| {
        ui.insert(video);
    });
    tree.layout(host);
    tree.paint(
        host,
        |cx, area, radius| cx.renderer.push_clip(area, radius),
        |cx| cx.renderer.pop_clip(),
    );
    host.renderer.render(0);
    host.renderer.buffer().pixels()[10 * 40 + 20].raw()
}

#[test]
fn a_host_that_cannot_overlay_paints_the_frame_image() {
    let mut host = host(false);
    let video = red_video(&mut host, 40, 20);
    let mut tree = Tree::default();
    let pixel = frame(&mut host, &mut tree, Video::new(&video).fit(ImageFit::Fill));
    assert_eq!(pixel & 0xffffff, 0xff0000);
    assert_eq!(host.placed.len(), 1);
}

#[test]
fn an_overlay_host_gets_the_area_and_paints_nothing() {
    let mut host = host(true);
    let video = red_video(&mut host, 40, 20);
    let mut tree = Tree::default();
    let pixel = frame(&mut host, &mut tree, Video::new(&video).fit(ImageFit::Cover));
    assert_eq!(pixel & 0xffffff, 0);
    assert_eq!(
        host.placed,
        [(
            LogicalRect::new(0.0, 0.0, 40.0, 20.0),
            ImageFit::Cover,
            VideoMode::Overlay
        )]
    );
}

#[test]
fn composited_mode_paints_even_on_an_overlay_host() {
    let mut host = host(true);
    let video = red_video(&mut host, 40, 20);
    let mut tree = Tree::default();
    let pixel = frame(&mut host, &mut tree, Video::new(&video).mode(VideoMode::Composited));
    assert_eq!(pixel & 0xffffff, 0xff0000);
}

#[test]
fn the_widget_fits_the_frames_into_its_area_by_default() {
    let mut host = host(true);
    let video = red_video(&mut host, 20, 20);
    let mut tree = Tree::default();
    frame(&mut host, &mut tree, Video::new(&video));
    assert_eq!(host.placed[0].1, ImageFit::Contain);
}

#[test]
fn a_video_updated_through_the_renderer_repaints() {
    let mut host = host(false);
    let video = red_video(&mut host, 40, 20);
    let mut tree = Tree::default();
    assert_eq!(
        frame(&mut host, &mut tree, Video::new(&video).fit(ImageFit::Fill)) & 0xffffff,
        0xff0000
    );
    let green = [0u8, 255, 0, 255].repeat(40 * 20);
    host.renderer
        .update_image(
            video.image(),
            ImageData::new(
                ImagePixels::Owned(green.into()),
                ImageFormat::Rgba8Premultiplied,
                40,
                20,
            ),
        )
        .unwrap();
    assert_eq!(
        frame(&mut host, &mut tree, Video::new(&video).fit(ImageFit::Fill)) & 0xffffff,
        0x00ff00
    );
}
