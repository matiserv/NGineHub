//! Ikony rysowane kreską na siatce 24×24.

use gpui::{AnyElement, App, IntoElement, RenderImage, Styled, Window, img, px, rgb, svg};
use ngine_core::badge::Badge;
use std::{cell::RefCell, collections::HashMap, sync::Arc};

macro_rules! icons {
    ($($name:ident: $body:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon {
            Brand(Badge),
            $($name,)*
        }

        impl Icon {
            fn source(self) -> &'static str {
                match self {
                    Icon::Brand(badge) => badge.svg(),
                    $(Icon::$name => concat!(
                        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" ",
                        "fill=\"none\" stroke=\"#ff6b2c\" stroke-width=\"1.9\" ",
                        "stroke-linecap=\"round\" stroke-linejoin=\"bevel\">",
                        $body,
                        "</svg>"
                    ),)*
                }
            }
        }
    };
}

icons! {
    Film: "<rect x='3' y='4' width='18' height='16' rx='2'/><path d='M3 9h18M8 4l3 5M14 4l3 5M10 12l5 2.5L10 17z'/>",
    Pause: "<path d='M9 5v14M15 5v14' stroke-width='3.2'/>",
    Info: "<circle cx='12' cy='12' r='9'/><path d='M11 11h1v5h1M12 7.5h.01'/>",
    Warning: "<path d='M10.3 4a2 2 0 0 1 3.4 0l8 14a2 2 0 0 1-1.7 3H4a2 2 0 0 1-1.7-3zM12 9v5M12 17v.1'/>",
    External: "<path d='M10 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-5M14 3h7v7M21 3 10 14'/>",
    Wheel: "<circle cx='12' cy='12' r='9'/><circle cx='12' cy='12' r='2.2'/><path d='M3.2 11h6.7M14.1 11h6.7M12 14.2V21'/>",
    Force: "<path d='M4 12h16M8 7l-5 5 5 5M16 7l5 5-5 5'/>",
    Lamp: "<circle cx='5' cy='12' r='2'/><circle cx='12' cy='12' r='2' fill='#ff6b2c'/><circle cx='19' cy='12' r='2'/><path d='M12 5v2M12 17v2'/>",
    Buttons: "<circle cx='12' cy='6' r='2.6'/><circle cx='18' cy='12' r='2.6'/><circle cx='12' cy='18' r='2.6'/><circle cx='6' cy='12' r='2.6'/>",
    Mousepad: "<rect x='3' y='5' width='18' height='14' rx='2.5'/><path d='M7 15h10'/>",
    Search: "<circle cx='10.5' cy='10.5' r='6.5'/><path d='M15.5 15.5L21 21'/>",
    Star: "<path d='M12 3.5l2.6 5.4 5.9.8-4.3 4.1 1 5.9L12 16.9l-5.2 2.8 1-5.9L3.5 9.7l5.9-.8z'/>",
    StarFull: "<path d='M12 3.5l2.6 5.4 5.9.8-4.3 4.1 1 5.9L12 16.9l-5.2 2.8 1-5.9L3.5 9.7l5.9-.8z' fill='#ff6b2c'/>",
    Shuffle: "<path d='M3 7h3.5c4 0 6 10 10 10H21M3 17h3.5c1.5 0 2.7-1.4 3.8-3.1M13 9.6C14 8.1 15 7 16.5 7H21M18 4l3 3-3 3M18 14l3 3-3 3'/>",
    Grid: "<rect x='3' y='3' width='7' height='7' rx='1.3'/><rect x='14' y='3' width='7' height='7' rx='1.3'/><rect x='3' y='14' width='7' height='7' rx='1.3'/><rect x='14' y='14' width='7' height='7' rx='1.3'/>",
    Download: "<path d='M12 3v12M7 10l5 5 5-5M4 16v4h16v-4'/>",
    Dial: "<path d='M4.5 17a9 9 0 1 1 15 0'/><path d='M12 13l4-5'/><circle cx='12' cy='13' r='1.2'/>",
    Curve: "<path d='M3 15c3 0 3-9 6-9s3 12 6 12 3-7 6-7'/>",
    Mic: "<rect x='9' y='3' width='6' height='11' rx='3'/><path d='M5 11a7 7 0 0 0 14 0M12 18v3'/>",
    MicOff: "<path d='M9 9v2a3 3 0 0 0 4.5 2.6M15 9.5V6a3 3 0 0 0-5.7-1.3M5 11a7 7 0 0 0 11 5.7M19 11a7 7 0 0 1-.6 2.8M12 18v3M4 4l16 16'/>",
    Headphones: "<path d='M4 16v-4a8 8 0 0 1 16 0v4'/><rect x='3' y='14' width='4.5' height='7' rx='1.5'/><rect x='16.5' y='14' width='4.5' height='7' rx='1.5'/>",
    Mouse: "<rect x='6' y='3' width='12' height='18' rx='6'/><path d='M12 7v3'/>",
    Keyboard: "<rect x='2.5' y='6' width='19' height='12' rx='2'/><path d='M6 10h.01M10 10h.01M14 10h.01M18 10h.01M8 14h8'/>",
    Screen: "<rect x='3' y='5' width='18' height='12' rx='2'/><path d='M7 9h4M7 13h7M9 21h6'/>",
    Bolt: "<path d='M13 3L5 13.5h6L10 21l8-10.5h-6z'/>",
    Gamepad: "<path d='M7 8h10a4.5 4.5 0 0 1 4.4 5.4l-.6 2.8a2.3 2.3 0 0 1-4 1L15 15.5H9l-1.8 1.7a2.3 2.3 0 0 1-4-1l-.6-2.8A4.5 4.5 0 0 1 7 8z'/><path d='M8 10.5v3M6.5 12h3M15.5 11h.01M17.5 12.8h.01'/>",
    Gear: "<circle cx='12' cy='12' r='3'/><path d='M12 3v2.5M12 18.5V21M3 12h2.5M18.5 12H21M5.6 5.6l1.8 1.8M16.6 16.6l1.8 1.8M18.4 5.6l-1.8 1.8M7.4 16.6l-1.8 1.8'/>",
    Plus: "<path d='M12 5v14M5 12h14'/>",
    Minus: "<path d='M5 12h14'/>",
    Trash: "<path d='M4 7h16M9 7V4h6v3M6.5 7l1 13h9l1-13M10 11v5M14 11v5'/>",
    Copy: "<rect x='8' y='8' width='12' height='12' rx='2'/><path d='M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2'/>",
    Left: "<path d='M14.5 6l-6 6 6 6'/>",
    Right: "<path d='M9.5 6l6 6-6 6'/>",
    Down: "<path d='M6 9.5l6 6 6-6'/>",
    Close: "<path d='M6 6l12 12M18 6L6 18'/>",
    Square: "<rect x='6' y='6' width='12' height='12' rx='1.5'/>",
    Check: "<path d='M5 12.5l4.5 4.5L19 7.5'/>",
    Refresh: "<path d='M20 5v6h-6M4 19v-6h6M5 8a8 8 0 0 1 14.5 2M19 16a8 8 0 0 1-14.5-2'/>",
    Undo: "<path d='M8 5L4 9l4 4M4 9h10a6 6 0 0 1 0 12h-3'/>",
    Folder: "<path d='M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z'/>",
    Save: "<path d='M5 4h11l4 4v10a2 2 0 0 1-2 2H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM8 4v5h7V4M8 20v-6h8v6'/>",
    Play: "<path d='M8 5l11 7-11 7z'/>",
    Record: "<circle cx='12' cy='12' r='8'/><circle cx='12' cy='12' r='3' fill='#ff6b2c'/>",
    Volume: "<path d='M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM15.5 9a4 4 0 0 1 0 6M18 6.5a8 8 0 0 1 0 11'/>",
    VolumeOff: "<path d='M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM16 10l5 5M21 10l-5 5'/>",
    Chat: "<path d='M5 4h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-7l-4.5 4v-4H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z'/>",
    Power: "<path d='M12 3v8M6.5 6.5a8 8 0 1 0 11 0'/>",
    Clock: "<circle cx='12' cy='12' r='8.5'/><path d='M12 7v5l3.5 2'/>",
    Analog: "<circle cx='12' cy='12' r='8.5'/><path d='M12 12V6.5M12 12l-3 3M12 3.5v1M12 19.5v1M3.5 12h1M19.5 12h1'/>",
    Calendar: "<rect x='4' y='5' width='16' height='15' rx='2'/><path d='M4 10h16M8 3v4M16 3v4'/>",
    Text: "<path d='M5 7V5h14v2M12 5v14M9 19h6'/>",
    Note: "<path d='M9 18V6l10-2v11'/><circle cx='6.5' cy='18' r='2.5'/><circle cx='16.5' cy='15' r='2.5'/>",
    Person: "<circle cx='12' cy='8' r='4'/><path d='M4.5 20a7.5 7.5 0 0 1 15 0'/>",
    Bar: "<rect x='3' y='9' width='18' height='6' rx='1.5'/><path d='M6 12h7' stroke-width='3'/>",
    Ring: "<circle cx='12' cy='12' r='8' opacity='.35'/><path d='M12 4a8 8 0 1 1-7.6 5.5' stroke-width='3'/>",
    Graph: "<path d='M4 4v16h16M7 15l4-5 3 3 5-7'/>",
    Number: "<path d='M9 4L7 20M17 4l-2 16M4.5 9h16M3.5 15h16'/>",
    Battery: "<rect x='3' y='8' width='16' height='8' rx='2'/><path d='M21.5 11v2M6 11v2M9 11v2M12 11v2'/>",
    Bars: "<path d='M4 20v-6M8 20V8M12 20v-9M16 20V5M20 20v-8'/>",
    Image: "<rect x='3' y='5' width='18' height='14' rx='2'/><circle cx='8.5' cy='10' r='1.5'/><path d='M4 17l5-4 3 2.5 4-4 5 4.5'/>",
    Heart: "<path d='M12 20S4 15 4 9.5A4.3 4.3 0 0 1 12 7.5a4.3 4.3 0 0 1 8 2C20 15 12 20 12 20z'/>",
    Frame: "<rect x='4' y='6' width='16' height='12'/>",
    Line: "<path d='M4 12h16'/>",
    Front: "<rect x='4' y='4' width='11' height='11' rx='1.5' fill='#ff6b2c'/><path d='M18 9h1a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1v-1'/>",
    Timer: "<circle cx='12' cy='13.5' r='7'/><path d='M12 10v3.5l2 1.5M9.5 3h5'/>",
    Motion: "<path d='M11 4l1.9 5.1L18 11l-5.1 1.9L11 18l-1.9-5.1L4 11l5.1-1.9zM18.5 15v5M16 17.5h5'/>",
    Binary: "<path d='M6 7h.01M12 7h.01M6 12h.01M18 12h.01M12 17h.01M18 17h.01' stroke-width='4.5'/><path d='M18 7h.01M12 12h.01M6 17h.01'/>",
    Clip: "<rect x='6' y='5' width='12' height='16' rx='2'/><path d='M9 5V3.5h6V5M9.5 11h5M9.5 15h5'/>",
}

// Skalowanie dużej tekstury w dół gubi cienkie poziome krawędzie. Używamy
// tego samego renderera co zasobnik i rozmiaru fizycznego bieżącego ekranu.
fn badge_image(badge: Badge, side: u32) -> Arc<RenderImage> {
    thread_local! {
        static IMAGES: RefCell<HashMap<(Badge, u32), Arc<RenderImage>>> = RefCell::default();
    }
    IMAGES.with_borrow_mut(|cache| {
        cache
            .entry((badge, side))
            .or_insert_with(|| {
                let mut bgra = badge.rgba(side, true, false);
                for pixel in bgra.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
                let buffer = image::RgbaImage::from_raw(side, side, bgra).unwrap();
                Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
            })
            .clone()
    })
}

pub fn icon(icon: Icon, size: f32, color: u32) -> AnyElement {
    // Znaki integracji zachowują własne kolory. Piktogramy kontrolek są
    // maskami, więc nadal pokazują stan aktywny, ostrzeżenia i brak dostępu.
    if let Icon::Brand(badge) = icon {
        return img(move |window: &mut Window, _: &mut App| {
            let side = (size * window.scale_factor()).round().max(1.) as u32;
            Some(Ok(badge_image(badge, side)))
        })
        .flex_none()
        .size(px(size))
        .into_any_element();
    }
    svg()
        .data(icon.source().as_bytes())
        .flex_none()
        .size(px(size))
        .text_color(rgb(color))
        .into_any_element()
}
