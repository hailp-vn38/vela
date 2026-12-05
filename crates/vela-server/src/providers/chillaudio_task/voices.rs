//! Voice catalog for the ChillAudio task API.
//!
//! Generated from `capcut_tts_api/Voice.json` (K07VN/capcut-tts-api@7ab87fb), excluding
//! digital-human records and duplicate voice types. The service decides availability.

use crate::providers::capabilities::VoiceOption;

/// One synthesizable voice: its service voice type, BCP 47 language and resource ID.
pub(crate) struct TaskVoice {
    pub(crate) id: &'static str,
    pub(crate) language: &'static str,
    pub(crate) resource_id: &'static str,
}

pub(crate) const TASK_VOICES: &[TaskVoice] = &[
    TaskVoice {
        id: "BV421_vivn_streaming",
        language: "vi-VN",
        resource_id: "7252594014782755330",
    },
    TaskVoice {
        id: "vi_female_huong",
        language: "vi-VN",
        resource_id: "7264854897953083905",
    },
    TaskVoice {
        id: "BV074_streaming_dsp",
        language: "vi-VN",
        resource_id: "7550087831092251920",
    },
    TaskVoice {
        id: "BV074_streaming",
        language: "vi-VN",
        resource_id: "7102355709945188865",
    },
    TaskVoice {
        id: "vi-VN-HoaiMyNeural",
        language: "vi-VN",
        resource_id: "7371666434650280464",
    },
    TaskVoice {
        id: "vi-VN-NamMinhNeural",
        language: "vi-VN",
        resource_id: "7371666524727153168",
    },
    TaskVoice {
        id: "BV075_streaming_vibrato_dsp",
        language: "vi-VN",
        resource_id: "7569450639810465040",
    },
    TaskVoice {
        id: "BV562_streaming",
        language: "vi-VN",
        resource_id: "7483736254694035984",
    },
    TaskVoice {
        id: "multi_female_yangguangnv_uranus_bigtts",
        language: "vi-VN",
        resource_id: "7637456432522218773",
    },
    TaskVoice {
        id: "multi_female_richgirl_uranus_bigtts",
        language: "vi-VN",
        resource_id: "7637460351541447956",
    },
    TaskVoice {
        id: "multi_female_quanweinv_uranus_bigtts",
        language: "vi-VN",
        resource_id: "7637458743197732117",
    },
    TaskVoice {
        id: "multi_female_stokie_uranus_bigtts",
        language: "vi-VN",
        resource_id: "7637456729696996628",
    },
    TaskVoice {
        id: "multi_female_sisi_uranus_bigtts",
        language: "vi-VN",
        resource_id: "7637455857285860629",
    },
    TaskVoice {
        id: "multi_female_daqi_uranus_bigtts",
        language: "vi-VN",
        resource_id: "7637451983389019409",
    },
    TaskVoice {
        id: "multi_female_xyf04auto_uranus_bigtts",
        language: "vi-VN",
        resource_id: "7637458743197732117",
    },
    TaskVoice {
        id: "multi_female_kiwi_uranus_bigtts",
        language: "vi-VN",
        resource_id: "7637457995882089749",
    },
    TaskVoice {
        id: "BV075_streaming_demon_dsp",
        language: "vi-VN",
        resource_id: "7569442422665661712",
    },
    TaskVoice {
        id: "th",
        language: "th-TH",
        resource_id: "7371666742055014913",
    },
    TaskVoice {
        id: "en_us_006",
        language: "en-US",
        resource_id: "7114563482518819329",
    },
    TaskVoice {
        id: "en_us_002",
        language: "en-US",
        resource_id: "7130515992936976897",
    },
    TaskVoice {
        id: "en_female_janeamber_mars_bigtts",
        language: "en-US",
        resource_id: "7538652405005700369",
    },
    TaskVoice {
        id: "en_female_emotional_moon_bigtts",
        language: "en-US",
        resource_id: "7114563483257016833",
    },
    TaskVoice {
        id: "BV452_streaming",
        language: "zh-CN",
        resource_id: "7543766515837848833",
    },
    TaskVoice {
        id: "id_female_icha_uranus_bigtts",
        language: "id-ID",
        resource_id: "7587328219989249296",
    },
    TaskVoice {
        id: "zh_female_xiaonan_lv_clone2",
        language: "zh-CN",
        resource_id: "7554226531451833617",
    },
    TaskVoice {
        id: "ICL_ja_female_zhiyu",
        language: "ja-JP",
        resource_id: "7579078759446285584",
    },
    TaskVoice {
        id: "ICL_ja_male_xinggan",
        language: "ja-JP",
        resource_id: "7522965008020540688",
    },
    TaskVoice {
        id: "BV510_streaming",
        language: "en-US",
        resource_id: "7081169180120060418",
    },
    TaskVoice {
        id: "DiT_fr_male_wit",
        language: "fr-FR",
        resource_id: "7573964692587023617",
    },
    TaskVoice {
        id: "ICL_ja_male_rap",
        language: "ja-JP",
        resource_id: "7573959040657591553",
    },
    TaskVoice {
        id: "en_female_sherry",
        language: "en-US",
        resource_id: "7278146554844680706",
    },
    TaskVoice {
        id: "ICL_jp_male_wutiaowu",
        language: "ja-JP",
        resource_id: "7527837025815334161",
    },
    TaskVoice {
        id: "DiT_es_male_bilunan",
        language: "es-ES",
        resource_id: "7597943534309690641",
    },
    TaskVoice {
        id: "DiT_es_male_agenting",
        language: "es-ES",
        resource_id: "7597890302053010704",
    },
    TaskVoice {
        id: "DiT_de_male_koubo",
        language: "de-DE",
        resource_id: "7584344912276114704",
    },
    TaskVoice {
        id: "en_us_010",
        language: "en-US",
        resource_id: "7114563482359435778",
    },
    TaskVoice {
        id: "BV433_streaming",
        language: "zh-CN",
        resource_id: "7436608032152228353",
    },
    TaskVoice {
        id: "ICL_jp_female_hatunemiku",
        language: "ja-JP",
        resource_id: "749455601346334",
    },
    TaskVoice {
        id: "ICL_ja_male_paoxiao",
        language: "ja-JP",
        resource_id: "7584702432115019009",
    },
    TaskVoice {
        id: "DiT_pt_male_wenrou",
        language: "pt-BR",
        resource_id: "7576131428711255297",
    },
    TaskVoice {
        id: "ICL_jp_female_tanhua",
        language: "ja-JP",
        resource_id: "7522976550736760065",
    },
    TaskVoice {
        id: "en_male_deadpool",
        language: "en-US",
        resource_id: "7231025912261644802",
    },
    TaskVoice {
        id: "BV421_thth_streaming_vibrato_dsp",
        language: "th-TH",
        resource_id: "7569439521352338689",
    },
    TaskVoice {
        id: "en-US-JennyMultilingualNeural",
        language: "en-US",
        resource_id: "7569439521352338689",
    },
    TaskVoice {
        id: "en",
        language: "en-US",
        resource_id: "7337657863390630401",
    },
    TaskVoice {
        id: "en_male_m03_classical",
        language: "en-US",
        resource_id: "7245192458206712322",
    },
    TaskVoice {
        id: "en_male_dramaqueen_zachk",
        language: "en-US",
        resource_id: "733719524381032",
    },
    TaskVoice {
        id: "BV213_streaming",
        language: "zh-CN",
        resource_id: "7372474337594446337",
    },
    TaskVoice {
        id: "BV503_streaming",
        language: "en-US",
        resource_id: "7081168775646548482",
    },
    TaskVoice {
        id: "ICL_id_female_hantuperempuan",
        language: "id-ID",
        resource_id: "7469006620379320848",
    },
    TaskVoice {
        id: "zh_female_guaiqiaogirl",
        language: "zh-CN",
        resource_id: "7473014336223449616",
    },
    TaskVoice {
        id: "en_female_nail_artist",
        language: "en-US",
        resource_id: "7393228944540963344",
    },
    TaskVoice {
        id: "DiT_es_female_bilunv",
        language: "es-ES",
        resource_id: "7598080655146192144",
    },
    TaskVoice {
        id: "zh_male_tangsengdsp",
        language: "zh-CN",
        resource_id: "7520150587619478801",
    },
    TaskVoice {
        id: "DiT_de_female_jiangshi",
        language: "de-DE",
        resource_id: "7584344912292777232",
    },
    TaskVoice {
        id: "zh_female_naying",
        language: "zh-CN",
        resource_id: "7436607833887478289",
    },
    TaskVoice {
        id: "ICL_en_female_little_cute_dsp",
        language: "en-US",
        resource_id: "7605129105306111233",
    },
    TaskVoice {
        id: "DiT_fr_female_soothing",
        language: "fr-FR",
        resource_id: "7573961077009042689",
    },
    TaskVoice {
        id: "en_male_trickster_stream",
        language: "en-US",
        resource_id: "7189462618589893121",
    },
    TaskVoice {
        id: "multi_male_M092_conversation_wvae_bigtts_cc",
        language: "zh-CN",
        resource_id: "7483453668117713425",
    },
    TaskVoice {
        id: "en_male_artistic_layne",
        language: "en-US",
        resource_id: "7337195454980952577",
    },
    TaskVoice {
        id: "ICL_ja_male_bobao2",
        language: "ja-JP",
        resource_id: "7579090923636755729",
    },
    TaskVoice {
        id: "BV567_streaming_dsp",
        language: "th-TH",
        resource_id: "7550069260152818960",
    },
    TaskVoice {
        id: "ICL_jp_male_yangguang",
        language: "ja-JP",
        resource_id: "752572180004351515",
    },
    TaskVoice {
        id: "en_male_death_rock",
        language: "en-US",
        resource_id: "7372472588859085313",
    },
    TaskVoice {
        id: "ICL_ja_female_lengjingnv",
        language: "ja-JP",
        resource_id: "7571602819283701009",
    },
    TaskVoice {
        id: "ICL_es_male_emo",
        language: "es-ES",
        resource_id: "7568807675337723137",
    },
    TaskVoice {
        id: "ICL_en_male_philosopher_dsp",
        language: "en-US",
        resource_id: "7525722920161725712",
    },
    TaskVoice {
        id: "ICL_ja_female_kuaizui02",
        language: "ja-JP",
        resource_id: "7522976550736678145",
    },
    TaskVoice {
        id: "en_us_007",
        language: "en-US",
        resource_id: "7114563482472681986",
    },
    TaskVoice {
        id: "ICL_en_female_ditie_dsp",
        language: "en-US",
        resource_id: "7572089965652315393",
    },
    TaskVoice {
        id: "en_female_soothing_mars_bigtts",
        language: "en-US",
        resource_id: "7526754143369760016",
    },
    TaskVoice {
        id: "BV072_streaming",
        language: "en-US",
        resource_id: "7028847457089884674",
    },
    TaskVoice {
        id: "ICL_es_male_jiqiren",
        language: "es-ES",
        resource_id: "7568807473923099920",
    },
    TaskVoice {
        id: "ICL_jp_male_zhenfennan",
        language: "ja-JP",
        resource_id: "7538698409633516816",
    },
    TaskVoice {
        id: "BV075_streaming_robot_dsp",
        language: "vi-VN",
        resource_id: "7538698409633516816",
    },
    TaskVoice {
        id: "multi_male_felipe_uranus_bigtts",
        language: "vi-VN",
        resource_id: "7637456729696996628",
    },
    TaskVoice {
        id: "multi_female_peiqi_uranus_bigtts",
        language: "vi-VN",
        resource_id: "7637458789033151751",
    },
    TaskVoice {
        id: "multi_female_xinwenjieshuo_uranus_bigtts",
        language: "vi-VN",
        resource_id: "7637455039719640327",
    },
    TaskVoice {
        id: "multi_female_tianmeijieshuo_uranus_bigtts",
        language: "vi-VN",
        resource_id: "7637460417295469832",
    },
    TaskVoice {
        id: "BV075_streaming",
        language: "vi-VN",
        resource_id: "7102355803792740865",
    },
    TaskVoice {
        id: "DiT_pt_male_shangren",
        language: "pt-BR",
        resource_id: "7576131970103643408",
    },
    TaskVoice {
        id: "ICL_jp_female_araisan",
        language: "ja-JP",
        resource_id: "7527796800649055489",
    },
    TaskVoice {
        id: "ICL_jp_male_dashu",
        language: "ja-JP",
        resource_id: "7527814111502077201",
    },
    TaskVoice {
        id: "DiT_en_female_jessie",
        language: "en-US",
        resource_id: "7564325260414160129",
    },
    TaskVoice {
        id: "zh_female_xiaoyue",
        language: "zh-CN",
        resource_id: "7543792542727425281",
    },
    TaskVoice {
        id: "zh_female_angela",
        language: "zh-CN",
        resource_id: "7473014770862395905",
    },
    TaskVoice {
        id: "multi_zh_male_youyoujunzi_moon_bigtts_cc",
        language: "zh-CN",
        resource_id: "7501234950042030608",
    },
    TaskVoice {
        id: "BV540_streaming",
        language: "en-US",
        resource_id: "7477925128651674113",
    },
    TaskVoice {
        id: "DiT_zh_male_xionger",
        language: "zh-CN",
        resource_id: "7564318793716059409",
    },
    TaskVoice {
        id: "ICL_id_male_deep_god_dsp",
        language: "id-ID",
        resource_id: "7605123605034208513",
    },
    TaskVoice {
        id: "zh_female_inspirational",
        language: "zh-CN",
        resource_id: "7473013595417088528",
    },
    TaskVoice {
        id: "en_female_loba_apex",
        language: "en-US",
        resource_id: "7360986396594541057",
    },
    TaskVoice {
        id: "ICL_ja_male_reborn",
        language: "ja-JP",
        resource_id: "7573954050379566337",
    },
    TaskVoice {
        id: "DiT_de_female_qingsong",
        language: "de-DE",
        resource_id: "7584344912292760848",
    },
    TaskVoice {
        id: "ICL_br_male_212M_LuizS",
        language: "pt-BR",
        resource_id: "7501618011829178896",
    },
    TaskVoice {
        id: "DiT_en_male_trickster",
        language: "en-US",
        resource_id: "7564317234814848273",
    },
    TaskVoice {
        id: "en_female_caroline_clone2",
        language: "en-US",
        resource_id: "7232136837861478913",
    },
    TaskVoice {
        id: "ICL_en_male_305M_JamieTr",
        language: "en-US",
        resource_id: "7501615071068426768",
    },
    TaskVoice {
        id: "ICL_en_male_kevin2",
        language: "en-US",
        resource_id: "7438551246824280592",
    },
    TaskVoice {
        id: "en_us_002_dsp",
        language: "en-US",
        resource_id: "7519722328935140624",
    },
    TaskVoice {
        id: "zh_female_sistermango",
        language: "zh-CN",
        resource_id: "7588056140685036817",
    },
    TaskVoice {
        id: "BV507_streaming",
        language: "en-US",
        resource_id: "7081168994673103362",
    },
    TaskVoice {
        id: "BV029_streaming",
        language: "en-US",
        resource_id: "6898240012404396546",
    },
    TaskVoice {
        id: "ICL_en_female_cc_bluetooth",
        language: "en-US",
        resource_id: "7427072447129588225",
    },
    TaskVoice {
        id: "DiT_pt_female_youya",
        language: "pt-BR",
        resource_id: "7576144104547945729",
    },
    TaskVoice {
        id: "ICL_en_female_lisa",
        language: "en-US",
        resource_id: "7491194157852004881",
    },
    TaskVoice {
        id: "ICL_ja_male_huolinan2",
        language: "ja-JP",
        resource_id: "7510072022672624913",
    },
    TaskVoice {
        id: "BV567_streaming_demon_dsp",
        language: "th-TH",
        resource_id: "7569443462295178512",
    },
    TaskVoice {
        id: "BV568_streaming",
        language: "th-TH",
        resource_id: "7569443462295178512",
    },
    TaskVoice {
        id: "multi_female_zendaya_uranus_bigtts",
        language: "th-TH",
        resource_id: "7569443462295178512",
    },
    TaskVoice {
        id: "ICL_en_male_317M_BrianJW",
        language: "en-US",
        resource_id: "7501615796456526352",
    },
    TaskVoice {
        id: "DiT_fr_female_sharp",
        language: "fr-FR",
        resource_id: "7573963007588371728",
    },
    TaskVoice {
        id: "ICL_en_male_310M_CoreyK",
        language: "en-US",
        resource_id: "7501615396093432337",
    },
    TaskVoice {
        id: "ICL_en_male_captain",
        language: "en-US",
        resource_id: "7510080106199665937",
    },
    TaskVoice {
        id: "ICL_ja_female_narrator",
        language: "ja-JP",
        resource_id: "7573956962279361809",
    },
    TaskVoice {
        id: "multi_female_wenjingmaomao_moon_bigtts_cc",
        language: "en-US",
        resource_id: "7501234865447113233",
    },
    TaskVoice {
        id: "DiT_zh_male_paoxiaoge",
        language: "zh-CN",
        resource_id: "7564296190074948865",
    },
    TaskVoice {
        id: "ICL_ja_male_gaoxiao",
        language: "ja-JP",
        resource_id: "7522976550736661761",
    },
    TaskVoice {
        id: "ICL_ja_male_cute",
        language: "ja-JP",
        resource_id: "7573955139086667009",
    },
    TaskVoice {
        id: "ICL_es_female_tt_Vivi",
        language: "es-ES",
        resource_id: "7501616990008644113",
    },
    TaskVoice {
        id: "ICL_es_male_tt_EdgarRu",
        language: "es-ES",
        resource_id: "7501616889173381633",
    },
    TaskVoice {
        id: "ICL_es_female_tt_RosaW",
        language: "es-ES",
        resource_id: "75016171499039011",
    },
    TaskVoice {
        id: "ICL_es_male_shenchen",
        language: "es-ES",
        resource_id: "7568807534438468865",
    },
    TaskVoice {
        id: "ICL_en_male_oogie2",
        language: "en-US",
        resource_id: "7438551608746578449",
    },
    TaskVoice {
        id: "id_male_putra_uranus_bigtts",
        language: "id-ID",
        resource_id: "7587328479071309073",
    },
    TaskVoice {
        id: "BV560_streaming",
        language: "vi-VN",
        resource_id: "7483736167565758992",
    },
];

/// Descriptor view of [`TASK_VOICES`], in the same order.
pub(crate) const VOICES: &[VoiceOption] = &[
    VoiceOption {
        id: "BV421_vivn_streaming",
        name: "Nhỏ Ngọt Ngào",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "vi_female_huong",
        name: "Giọng Nữ Phổ Thông",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "BV074_streaming_dsp",
        name: "Giọng Bé",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "BV074_streaming",
        name: "Cô Gái Hoạt Ngôn",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "vi-VN-HoaiMyNeural",
        name: "Hoai My",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "vi-VN-NamMinhNeural",
        name: "Nam Minh",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "BV075_streaming_vibrato_dsp",
        name: "Việt Méo",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "BV562_streaming",
        name: "Mai",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_yangguangnv_uranus_bigtts",
        name: "Ban Mai",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_richgirl_uranus_bigtts",
        name: "Review Phim new",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_quanweinv_uranus_bigtts",
        name: "Bản Tin 1",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_stokie_uranus_bigtts",
        name: "Review Phim 4",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_sisi_uranus_bigtts",
        name: "Bản Tin nữ",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_daqi_uranus_bigtts",
        name: "Review Phim 3",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_xyf04auto_uranus_bigtts",
        name: "Review Phim 2",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_kiwi_uranus_bigtts",
        name: "Sunny Idol",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "BV075_streaming_demon_dsp",
        name: "Kenny Đại Đế",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "th",
        name: "ThaiLand 3",
        languages: &["th-TH"],
        model: None,
    },
    VoiceOption {
        id: "en_us_006",
        name: "EN US 2",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "en_us_002",
        name: "EN US",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "en_female_janeamber_mars_bigtts",
        name: "Janeamber",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "en_female_emotional_moon_bigtts",
        name: "Emotional",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "BV452_streaming",
        name: "Vũ hán",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "id_female_icha_uranus_bigtts",
        name: "Icathian",
        languages: &["id-ID"],
        model: None,
    },
    VoiceOption {
        id: "zh_female_xiaonan_lv_clone2",
        name: "旅遊主播",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "ICL_ja_female_zhiyu",
        name: "Lovely Idol",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "ICL_ja_male_xinggan",
        name: "Xinggan",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "BV510_streaming",
        name: "English",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "DiT_fr_male_wit",
        name: "Wit",
        languages: &["fr-FR"],
        model: None,
    },
    VoiceOption {
        id: "ICL_ja_male_rap",
        name: "Rap",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "en_female_sherry",
        name: "Sherry",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_jp_male_wutiaowu",
        name: "クールな青年",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "DiT_es_male_bilunan",
        name: "Señor entusiasta",
        languages: &["es-ES"],
        model: None,
    },
    VoiceOption {
        id: "DiT_es_male_agenting",
        name: "Agenting",
        languages: &["es-ES"],
        model: None,
    },
    VoiceOption {
        id: "DiT_de_male_koubo",
        name: "Koubo",
        languages: &["de-DE"],
        model: None,
    },
    VoiceOption {
        id: "en_us_010",
        name: "Chrming Male",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "BV433_streaming",
        name: "電視廣告",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "ICL_jp_female_hatunemiku",
        name: "Hatunemiku",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "ICL_ja_male_paoxiao",
        name: "Ơaoxiao",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "DiT_pt_male_wenrou",
        name: "Wenrou",
        languages: &["pt-BR"],
        model: None,
    },
    VoiceOption {
        id: "ICL_jp_female_tanhua",
        name: "Tanhua",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "en_male_deadpool",
        name: "Deadpool",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "BV421_thth_streaming_vibrato_dsp",
        name: "ThaiLand 2",
        languages: &["th-TH"],
        model: None,
    },
    VoiceOption {
        id: "en-US-JennyMultilingualNeural",
        name: "Jenny",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "en",
        name: "Male Eng",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "en_male_m03_classical",
        name: "Classical Music",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "en_male_dramaqueen_zachk",
        name: "Dramaaa",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "BV213_streaming",
        name: "Dramaaa",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "BV503_streaming",
        name: "Energetic Famale",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_id_female_hantuperempuan",
        name: "Hantuperempuan",
        languages: &["id-ID"],
        model: None,
    },
    VoiceOption {
        id: "zh_female_guaiqiaogirl",
        name: "Guaiqiaogirl",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "en_female_nail_artist",
        name: "Artist",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "DiT_es_female_bilunv",
        name: "Female Bilunv",
        languages: &["es-ES"],
        model: None,
    },
    VoiceOption {
        id: "zh_male_tangsengdsp",
        name: "Tangsengdsp",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "DiT_de_female_jiangshi",
        name: "TieFE Dozen",
        languages: &["de-DE"],
        model: None,
    },
    VoiceOption {
        id: "zh_female_naying",
        name: "Naying",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "ICL_en_female_little_cute_dsp",
        name: "Cute Girl",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "DiT_fr_female_soothing",
        name: "Douce",
        languages: &["fr-FR"],
        model: None,
    },
    VoiceOption {
        id: "en_male_trickster_stream",
        name: "Trickster",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "multi_male_M092_conversation_wvae_bigtts_cc",
        name: "conversation",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "en_male_artistic_layne",
        name: "Mentor",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_ja_male_bobao2",
        name: "穏やかな声優",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "BV567_streaming_dsp",
        name: "เด็กเสียง",
        languages: &["th-TH"],
        model: None,
    },
    VoiceOption {
        id: "ICL_jp_male_yangguang",
        name: "Yangguang",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "en_male_death_rock",
        name: "Grim Rock",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_ja_female_lengjingnv",
        name: "女性AI",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "ICL_es_male_emo",
        name: "Diablomalo",
        languages: &["es-ES"],
        model: None,
    },
    VoiceOption {
        id: "ICL_en_male_philosopher_dsp",
        name: "Narrator",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_ja_female_kuaizui02",
        name: "マネージャー",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "en_us_007",
        name: "Male Profess",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_en_female_ditie_dsp",
        name: "Creepy female",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "en_female_soothing_mars_bigtts",
        name: "Female Teacher",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "BV072_streaming",
        name: "Suaraaa",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_es_male_jiqiren",
        name: "Male Jiqiren",
        languages: &["es-ES"],
        model: None,
    },
    VoiceOption {
        id: "ICL_jp_male_zhenfennan",
        name: "少年ヒーロー",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "BV075_streaming_robot_dsp",
        name: "Robot VN",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "multi_male_felipe_uranus_bigtts",
        name: "Giọng Nam Trầm",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_peiqi_uranus_bigtts",
        name: "Giọng Gái Mới Lớn",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_xinwenjieshuo_uranus_bigtts",
        name: "Nam bản tin",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_tianmeijieshuo_uranus_bigtts",
        name: "Quên Tên Tự Test",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "BV075_streaming",
        name: "Thanh Niên Tự Tin",
        languages: &["vi-VN"],
        model: None,
    },
    VoiceOption {
        id: "DiT_pt_male_shangren",
        name: "Empresário Frio",
        languages: &["pt-BR"],
        model: None,
    },
    VoiceOption {
        id: "ICL_jp_female_araisan",
        name: "天真爛漫な娘",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "ICL_jp_male_dashu",
        name: "Dashu",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "DiT_en_female_jessie",
        name: "Jessie",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "zh_female_xiaoyue",
        name: "Xiaoyue",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "zh_female_angela",
        name: "暗夜蘿莉",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "multi_zh_male_youyoujunzi_moon_bigtts_cc",
        name: "Rizki",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "BV540_streaming",
        name: "Desti",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "DiT_zh_male_xionger",
        name: "XiaoChao",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "ICL_id_male_deep_god_dsp",
        name: "Deep God",
        languages: &["id-ID"],
        model: None,
    },
    VoiceOption {
        id: "zh_female_inspirational",
        name: "溫柔姐姐",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "en_female_loba_apex",
        name: "Robaa",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_ja_male_reborn",
        name: "厳しい先生",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "DiT_de_female_qingsong",
        name: "Sanfte Führerin",
        languages: &["de-DE"],
        model: None,
    },
    VoiceOption {
        id: "ICL_br_male_212M_LuizS",
        name: "Contra",
        languages: &["pt-BR"],
        model: None,
    },
    VoiceOption {
        id: "DiT_en_male_trickster",
        name: "Trickster",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "en_female_caroline_clone2",
        name: "Excited",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_en_male_305M_JamieTr",
        name: "Tinn",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_en_male_kevin2",
        name: "Mischief",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "en_us_002_dsp",
        name: "Dolly famle",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "zh_female_sistermango",
        name: "語音助理",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "BV507_streaming",
        name: "Cute Boy",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "BV029_streaming",
        name: "American Female",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_en_female_cc_bluetooth",
        name: "Bluetooth",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "DiT_pt_female_youya",
        name: "Youya",
        languages: &["pt-BR"],
        model: None,
    },
    VoiceOption {
        id: "ICL_en_female_lisa",
        name: "Lisa",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_ja_male_huolinan2",
        name: "爽やかメンズ",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "BV567_streaming_demon_dsp",
        name: "Thailand",
        languages: &["th-TH"],
        model: None,
    },
    VoiceOption {
        id: "BV568_streaming",
        name: "นภา",
        languages: &["th-TH"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_zendaya_uranus_bigtts",
        name: "สุนิสา",
        languages: &["th-TH"],
        model: None,
    },
    VoiceOption {
        id: "ICL_en_male_317M_BrianJW",
        name: "BrianJW",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "DiT_fr_female_sharp",
        name: "sharp",
        languages: &["fr-FR"],
        model: None,
    },
    VoiceOption {
        id: "ICL_en_male_310M_CoreyK",
        name: "Kai",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_en_male_captain",
        name: "Captain",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "ICL_ja_female_narrator",
        name: "narrator",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "multi_female_wenjingmaomao_moon_bigtts_cc",
        name: "Daiana",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "DiT_zh_male_paoxiaoge",
        name: "paoxiaoge",
        languages: &["zh-CN"],
        model: None,
    },
    VoiceOption {
        id: "ICL_ja_male_gaoxiao",
        name: "gaoxiao",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "ICL_ja_male_cute",
        name: "cute",
        languages: &["ja-JP"],
        model: None,
    },
    VoiceOption {
        id: "ICL_es_female_tt_Vivi",
        name: "Lía",
        languages: &["es-ES"],
        model: None,
    },
    VoiceOption {
        id: "ICL_es_male_tt_EdgarRu",
        name: "EdgarRu",
        languages: &["es-ES"],
        model: None,
    },
    VoiceOption {
        id: "ICL_es_female_tt_RosaW",
        name: "Lina",
        languages: &["es-ES"],
        model: None,
    },
    VoiceOption {
        id: "ICL_es_male_shenchen",
        name: "Lavana",
        languages: &["es-ES"],
        model: None,
    },
    VoiceOption {
        id: "ICL_en_male_oogie2",
        name: "Oogie",
        languages: &["en-US"],
        model: None,
    },
    VoiceOption {
        id: "id_male_putra_uranus_bigtts",
        name: "Uranus",
        languages: &["id-ID"],
        model: None,
    },
    VoiceOption {
        id: "BV560_streaming",
        name: "Alex Đại Đế",
        languages: &["vi-VN"],
        model: None,
    },
];

pub(crate) fn find(id: &str) -> Option<&'static TaskVoice> {
    TASK_VOICES.iter().find(|voice| voice.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_voices_mirror_task_voices() {
        assert_eq!(VOICES.len(), TASK_VOICES.len());
        for (option, voice) in VOICES.iter().zip(TASK_VOICES) {
            assert_eq!(option.id, voice.id);
            assert_eq!(option.languages, &[voice.language]);
        }
    }

    #[test]
    fn voice_types_are_unique() {
        let mut ids: Vec<_> = TASK_VOICES.iter().map(|voice| voice.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), TASK_VOICES.len());
    }
}
