//! `text_enum!`: an enum stored as a text column, with `as_str` and `parse`.
//! With `default V`, it also gets `from_db`, which reads unknown text as `V`.

macro_rules! text_enum {
    (
        $(#[$meta:meta])* $vis:vis enum $name:ident {
            $($(#[$vmeta:meta])* $variant:ident => $text:literal),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        $vis enum $name {
            $($(#[$vmeta])* $variant),+
        }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }

            #[allow(dead_code)]
            pub(crate) fn parse(text: &str) -> Option<Self> {
                match text {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
    (
        $(#[$meta:meta])* $vis:vis enum $name:ident {
            $($(#[$vmeta:meta])* $variant:ident => $text:literal),+ $(,)?
        } default $default:ident
    ) => {
        text_enum! { $(#[$meta])* $vis enum $name { $($(#[$vmeta])* $variant => $text),+ } }

        impl $name {
            pub(crate) fn from_db(text: &str) -> Self {
                Self::parse(text).unwrap_or(Self::$default)
            }
        }
    };
}
