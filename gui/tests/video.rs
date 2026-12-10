use blit_gui::{
    image::ImageHandle,
    video::{VideoHandle, VideoMode},
};

fn video() -> VideoHandle {
    VideoHandle::new(ImageHandle::new(0, blit::Size::new(16, 9)))
}

#[test]
fn a_new_video_is_paused_with_full_volume() {
    let video = video();
    assert!(!video.is_playing() && !video.is_muted() && !video.is_looping());
    assert_eq!(video.volume(), 1.0);
    assert_eq!(
        (video.position(), video.duration(), video.is_ended()),
        (0.0, None, false)
    );
    assert_eq!(video.size(), blit::Size::new(16, 9));
}

#[test]
fn controls_bump_the_revision_and_clones_share_state() {
    let video = video();
    let other = video.clone();
    let revision = video.revision();
    other.play();
    assert!(video.is_playing());
    assert_ne!(video.revision(), revision);
    video.set_muted(true);
    other.set_looping(true);
    assert!(other.is_muted() && video.is_looping());
    assert!(video != self::video());
    assert!(!video.is_uniquely_owned());
}

#[test]
fn volume_is_clamped_and_seek_is_taken_once() {
    let video = video();
    video.set_volume(3.0);
    assert_eq!(video.volume(), 1.0);
    video.set_volume(-1.0);
    assert_eq!(video.volume(), 0.0);
    video.seek(-4.0);
    assert_eq!(video.take_seek(), Some(0.0));
    assert_eq!(video.take_seek(), None);
    video.seek(12.5);
    assert_eq!(video.position(), 12.5);
}

#[test]
fn playing_a_finished_video_starts_over() {
    let video = video();
    video.report(10.0, Some(10.0), true);
    assert!(video.is_ended());
    video.play();
    assert_eq!(video.take_seek(), Some(0.0));
    video.report(1.0, Some(10.0), false);
    assert_eq!((video.position(), video.duration()), (1.0, Some(10.0)));
}

#[test]
fn overlay_is_the_default_mode() {
    assert_eq!(VideoMode::default(), VideoMode::Overlay);
}
