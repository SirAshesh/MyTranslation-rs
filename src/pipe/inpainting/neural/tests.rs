use super::*;

#[test]
fn mask_bounds_returns_global_extent() {
    let mut mask = vec![false; 6 * 4];
    mask[4 + 6] = true;
    mask[2 * 6 + 1] = true;

    assert_eq!(mask_bounds(&mask, 6, (10, 20)), Some((11, 21, 14, 22)));
    assert_eq!(mask_bounds(&[false; 4], 2, (0, 0)), None);
}

#[test]
fn context_window_stays_inside_image_and_covers_hole() {
    assert_eq!(context_window((0, 0, 9, 9), 700, 900), (0, 0, 512, 512));
    assert_eq!(context_window((690, 890, 699, 899), 700, 900), (188, 388, 512, 512));
    assert_eq!(context_window((10, 10, 19, 19), 300, 200), (0, 0, 300, 200));

    let (left, top, width, height) = context_window((100, 100, 700, 300), 2000, 2000);
    assert!(left <= 100 && left + width > 700);
    assert!(top <= 100 && top + height > 300);
}

#[test]
fn grayscale_detection_ignores_small_tint() {
    let mut image = RgbImage::from_pixel(4, 4, Rgb([120, 122, 119]));
    assert!(is_grayscale(&image));
    image.put_pixel(1, 1, Rgb([200, 120, 120]));
    assert!(!is_grayscale(&image));
}

#[test]
fn flat_background_spares_ink_hugging_the_hole_edge() {
    let mut image = RgbImage::from_pixel(40, 40, Rgb([240, 240, 240]));
    let mut hole = GrayImage::new(40, 40);
    for y in 10..30 {
        for x in 10..30 {
            hole.put_pixel(x, y, Luma([255]));
        }
    }
    for y in 0..40 {
        image.put_pixel(9, y, Rgb([0, 0, 0]));
        image.put_pixel(10, y, Rgb([0, 0, 0]));
    }
    image.put_pixel(22, 20, Rgb([0, 0, 0]));

    let (_, ink) = flat_background(&image, &hole).expect("dominant colour");
    assert_eq!(ink.get_pixel(10, 20)[0], 0);
    assert_eq!(ink.get_pixel(22, 20)[0], 255);
}

#[test]
fn flat_background_limits_the_hole_to_ink_on_a_dominant_colour() {
    let mut image = RgbImage::from_pixel(40, 40, Rgb([240, 240, 240]));
    let mut hole = GrayImage::new(40, 40);
    for y in 10..30 {
        for x in 10..30 {
            hole.put_pixel(x, y, Luma([255]));
        }
    }
    image.put_pixel(20, 20, Rgb([0, 0, 0]));

    let (color, ink) = flat_background(&image, &hole).expect("dominant colour");
    assert_eq!(color, Rgb([240, 240, 240]));
    assert_eq!(ink.get_pixel(21, 21)[0], 255);
    assert_eq!(ink.get_pixel(12, 12)[0], 0);

    for y in 10..30 {
        for x in 10..30 {
            image.put_pixel(x, y, Rgb([(x * 12) as u8, (y * 6) as u8, 90]));
        }
    }
    assert!(flat_background(&image, &hole).is_none());
}

#[test]
fn blend_pixel_feathers_and_neutralises_tint() {
    let original = Rgb([100, 100, 100]);
    let generated = Rgb([200, 210, 190]);

    assert_eq!(blend_pixel(&original, &generated, 0.0, false), original);
    assert_eq!(blend_pixel(&original, &generated, 1.0, false), generated);
    let gray = blend_pixel(&original, &generated, 1.0, true);
    assert_eq!(gray[0], gray[1]);
    assert_eq!(gray[1], gray[2]);
}
