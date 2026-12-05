//! The game's text in English, Hebrew and Arabic.

/// A language of the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    /// English.
    #[default]
    English,
    /// Hebrew, right to left.
    Hebrew,
    /// Arabic, right to left.
    Arabic,
}

/// A piece of the interface's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    Title,
    Goal,
    Play,
    Settings,
    Quit,
    Paused,
    Resume,
    MainMenu,
    Back,
    Volume,
    Sensitivity,
    Language,
    Hint,
    Finished,
    PlayAgain,
}

impl Language {
    /// Every language, in the order the settings list them.
    pub const ALL: [Self; 3] = [Self::English, Self::Hebrew, Self::Arabic];

    /// The language's name, written in itself.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Hebrew => "עברית",
            Self::Arabic => "العربية",
        }
    }

    /// Whether the interface reads right to left.
    pub fn rtl(self) -> bool {
        matches!(self, Self::Hebrew | Self::Arabic)
    }

    /// `text` in this language.
    pub fn text(self, text: Text) -> &'static str {
        use Language::{Arabic as Ar, English as En, Hebrew as He};
        match (text, self) {
            (Text::Title, En) => "Beacons",
            (Text::Title, He) => "משואות",
            (Text::Title, Ar) => "المنارات",
            (Text::Goal, En) => "Light the five beacons of the island.",
            (Text::Goal, He) => "הדליקו את חמש המשואות של האי.",
            (Text::Goal, Ar) => "أضئ منارات الجزيرة الخمس.",
            (Text::Play, En) => "Play",
            (Text::Play, He) => "לשחק",
            (Text::Play, Ar) => "العب",
            (Text::Settings, En) => "Settings",
            (Text::Settings, He) => "הגדרות",
            (Text::Settings, Ar) => "الإعدادات",
            (Text::Quit, En) => "Quit",
            (Text::Quit, He) => "יציאה",
            (Text::Quit, Ar) => "خروج",
            (Text::Paused, En) => "Paused",
            (Text::Paused, He) => "המשחק מושהה",
            (Text::Paused, Ar) => "اللعبة متوقفة",
            (Text::Resume, En) => "Resume",
            (Text::Resume, He) => "להמשיך",
            (Text::Resume, Ar) => "متابعة",
            (Text::MainMenu, En) => "Main menu",
            (Text::MainMenu, He) => "תפריט ראשי",
            (Text::MainMenu, Ar) => "القائمة الرئيسية",
            (Text::Back, En) => "Back",
            (Text::Back, He) => "חזרה",
            (Text::Back, Ar) => "رجوع",
            (Text::Volume, En) => "Volume",
            (Text::Volume, He) => "עוצמת הקול",
            (Text::Volume, Ar) => "مستوى الصوت",
            (Text::Sensitivity, En) => "Camera sensitivity",
            (Text::Sensitivity, He) => "רגישות המצלמה",
            (Text::Sensitivity, Ar) => "حساسية الكاميرا",
            (Text::Language, En) => "Language",
            (Text::Language, He) => "שפה",
            (Text::Language, Ar) => "اللغة",
            (Text::Hint, En) => "Press E to light the beacon",
            (Text::Hint, He) => "לחצו על E כדי להדליק את המשואה",
            (Text::Hint, Ar) => "اضغط E لإضاءة المنارة",
            (Text::Finished, En) => "Every beacon is lit!",
            (Text::Finished, He) => "כל המשואות דולקות!",
            (Text::Finished, Ar) => "أُضيئت كل المنارات!",
            (Text::PlayAgain, En) => "Play again",
            (Text::PlayAgain, He) => "לשחק שוב",
            (Text::PlayAgain, Ar) => "العب مرة أخرى",
        }
    }

    /// How many of the five beacons are lit.
    pub fn beacons_lit(self, lit: usize) -> String {
        match self {
            Self::English => format!("Beacons lit: {lit} of 5"),
            Self::Hebrew => format!("משואות דולקות: {lit} מתוך 5"),
            Self::Arabic => format!("المنارات المضاءة: {lit} من 5"),
        }
    }

    /// A time in whole seconds.
    pub fn time(self, seconds: f32) -> String {
        let seconds = seconds.round() as u32;
        let (minutes, seconds) = (seconds / 60, seconds % 60);
        match self {
            Self::English => format!("Time: {minutes}:{seconds:02}"),
            Self::Hebrew => format!("זמן: {minutes}:{seconds:02}"),
            Self::Arabic => format!("الوقت: {minutes}:{seconds:02}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_to_left_languages_are_marked() {
        assert!(!Language::English.rtl());
        assert!(Language::Hebrew.rtl());
        assert!(Language::Arabic.rtl());
        assert_eq!(Language::Hebrew.time(125.4), "זמן: 2:05");
    }
}
