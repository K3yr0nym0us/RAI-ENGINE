//! Built-in game texts of the menu (catalog namespace `game`), in every
//! built-in language: en, es, de, pt-BR, zh-Hans and ja.

use crate::i18n::{LocalizedText, TextId, TextValue};

pub const NAMESPACE: &str = "game";

/// `(key, en, [es, de, pt-BR, zh-Hans, ja])`.
pub const GAME_MENU_MESSAGES: &[(&str, &str, [&str; 5])] = &[
    (
        "menu.title",
        "Settings",
        ["Ajustes", "Einstellungen", "Configurações", "设置", "設定"],
    ),
    (
        "menu.tab.graphics",
        "Graphics",
        ["Gráficos", "Grafik", "Gráficos", "画面", "グラフィック"],
    ),
    (
        "menu.tab.audio",
        "Audio",
        ["Audio", "Audio", "Áudio", "音频", "サウンド"],
    ),
    (
        "menu.tab.controls",
        "Controls",
        ["Controles", "Steuerung", "Controles", "控制", "操作"],
    ),
    (
        "menu.tab.game",
        "Game",
        ["Juego", "Spiel", "Jogo", "游戏", "ゲーム"],
    ),
    (
        "menu.quality",
        "Quality preset",
        [
            "Calidad general",
            "Qualitätsstufe",
            "Predefinição de qualidade",
            "画质预设",
            "画質プリセット",
        ],
    ),
    (
        "menu.textures",
        "Texture quality",
        [
            "Calidad de texturas",
            "Texturqualität",
            "Qualidade das texturas",
            "纹理质量",
            "テクスチャ品質",
        ],
    ),
    (
        "menu.shadows",
        "Shadows",
        ["Sombras", "Schatten", "Sombras", "阴影", "影"],
    ),
    (
        "menu.reflections",
        "Reflections",
        ["Reflejos", "Spiegelungen", "Reflexos", "反射", "反射"],
    ),
    (
        "menu.antialiasing",
        "Anti-aliasing",
        [
            "Antialiasing",
            "Kantenglättung",
            "Antisserrilhamento",
            "抗锯齿",
            "アンチエイリアス",
        ],
    ),
    (
        "menu.fps_limit",
        "Frame rate limit",
        [
            "Límite de FPS",
            "Bildratenlimit",
            "Limite de FPS",
            "帧率上限",
            "フレームレート上限",
        ],
    ),
    (
        "menu.vsync",
        "V-Sync",
        [
            "Sincronización vertical",
            "V-Sync",
            "Sincronização vertical",
            "垂直同步",
            "垂直同期",
        ],
    ),
    (
        "menu.fullscreen",
        "Full screen",
        [
            "Pantalla completa",
            "Vollbild",
            "Tela cheia",
            "全屏",
            "フルスクリーン",
        ],
    ),
    (
        "menu.master_volume",
        "Master volume",
        [
            "Volumen general",
            "Gesamtlautstärke",
            "Volume geral",
            "主音量",
            "全体音量",
        ],
    ),
    (
        "menu.ui_volume",
        "Menu sounds",
        [
            "Sonidos del menú",
            "Menütöne",
            "Sons do menu",
            "菜单音效",
            "メニュー音",
        ],
    ),
    (
        "menu.sensitivity",
        "Look sensitivity",
        [
            "Sensibilidad de la mirada",
            "Blickempfindlichkeit",
            "Sensibilidade da câmera",
            "视角灵敏度",
            "視点感度",
        ],
    ),
    (
        "menu.invert_y",
        "Invert Y axis",
        [
            "Invertir eje Y",
            "Y-Achse umkehren",
            "Inverter eixo Y",
            "反转Y轴",
            "Y軸反転",
        ],
    ),
    (
        "menu.bind_up",
        "Move up",
        ["Subir", "Nach oben", "Subir", "上移", "上移動"],
    ),
    (
        "menu.bind_down",
        "Move down",
        ["Bajar", "Nach unten", "Descer", "下移", "下移動"],
    ),
    (
        "menu.bind_forward",
        "Move forward",
        ["Avanzar", "Vorwärts", "Avançar", "前进", "前進"],
    ),
    (
        "menu.bind_back",
        "Move back",
        ["Retroceder", "Rückwärts", "Recuar", "后退", "後退"],
    ),
    (
        "menu.bind_left",
        "Move left",
        ["Izquierda", "Links", "Esquerda", "左移", "左移動"],
    ),
    (
        "menu.bind_right",
        "Move right",
        ["Derecha", "Rechts", "Direita", "右移", "右移動"],
    ),
    (
        "menu.bind_sprint",
        "Sprint",
        ["Correr", "Sprinten", "Correr", "冲刺", "ダッシュ"],
    ),
    (
        "menu.bind_jump",
        "Jump",
        ["Saltar", "Springen", "Pular", "跳跃", "ジャンプ"],
    ),
    (
        "menu.bind_crouch",
        "Crouch",
        ["Agacharse", "Ducken", "Agachar", "下蹲", "しゃがむ"],
    ),
    (
        "menu.bind_aim",
        "Aim",
        ["Apuntar", "Zielen", "Mirar", "瞄准", "狙う"],
    ),
    (
        "menu.bind_interact",
        "Interact / pick up",
        [
            "Interactuar / recoger",
            "Interagieren / aufheben",
            "Interagir / pegar",
            "互动 / 拾取",
            "調べる / 拾う",
        ],
    ),
    (
        "menu.language",
        "Language",
        ["Idioma", "Sprache", "Idioma", "语言", "言語"],
    ),
    (
        "menu.hud",
        "Show HUD",
        [
            "Mostrar HUD",
            "HUD anzeigen",
            "Mostrar HUD",
            "显示界面",
            "HUD表示",
        ],
    ),
    (
        "menu.fov",
        "Field of view",
        [
            "Campo de visión",
            "Sichtfeld",
            "Campo de visão",
            "视野",
            "視野角",
        ],
    ),
    (
        "menu.ui_motion",
        "Menu animations",
        [
            "Animaciones del menú",
            "Menüanimationen",
            "Animações do menu",
            "菜单动画",
            "メニュー演出",
        ],
    ),
    (
        "menu.resume",
        "Resume",
        ["Continuar", "Fortsetzen", "Continuar", "继续", "再開"],
    ),
    (
        "menu.restart",
        "Restart level",
        [
            "Reiniciar nivel",
            "Level neu starten",
            "Reiniciar fase",
            "重新开始关卡",
            "レベルをやり直す",
        ],
    ),
    (
        "menu.quit",
        "Quit game",
        [
            "Salir del juego",
            "Spiel beenden",
            "Sair do jogo",
            "退出游戏",
            "ゲーム終了",
        ],
    ),
    (
        "menu.hint",
        "Arrows: move and change · Enter: select · Tab: next tab · Esc: back",
        [
            "Flechas: mover y cambiar · Intro: elegir · Tab: pestaña · Esc: volver",
            "Pfeile: bewegen und ändern · Enter: wählen · Tab: Reiter · Esc: zurück",
            "Setas: mover e alterar · Enter: escolher · Tab: aba · Esc: voltar",
            "方向键：移动和更改 · 回车：选择 · Tab：切换页 · Esc：返回",
            "矢印：移動と変更 · Enter：決定 · Tab：次のタブ · Esc：戻る",
        ],
    ),
    (
        "menu.press_key",
        "Press a key…",
        [
            "Pulsa una tecla…",
            "Taste drücken…",
            "Pressione uma tecla…",
            "请按键…",
            "キーを押してください…",
        ],
    ),
    ("menu.value.on", "On", ["Sí", "Ein", "Ligado", "开", "オン"]),
    (
        "menu.value.off",
        "Off",
        ["No", "Aus", "Desligado", "关", "オフ"],
    ),
    (
        "menu.value.low",
        "Low",
        ["Baja", "Niedrig", "Baixa", "低", "低"],
    ),
    (
        "menu.value.medium",
        "Medium",
        ["Media", "Mittel", "Média", "中", "中"],
    ),
    (
        "menu.value.high",
        "High",
        ["Alta", "Hoch", "Alta", "高", "高"],
    ),
    (
        "menu.value.ultra",
        "Ultra",
        ["Ultra", "Ultra", "Ultra", "极高", "最高"],
    ),
    (
        "menu.value.custom",
        "Custom",
        [
            "Personalizada",
            "Benutzerdefiniert",
            "Personalizada",
            "自定义",
            "カスタム",
        ],
    ),
    ("menu.value.taa", "TAA", ["TAA", "TAA", "TAA", "TAA", "TAA"]),
    (
        "menu.value.ssr",
        "Screen space",
        [
            "En pantalla",
            "Bildschirmraum",
            "Em tela",
            "屏幕空间",
            "スクリーン空間",
        ],
    ),
    (
        "menu.value.rt",
        "Ray traced",
        [
            "Trazado de rayos",
            "Raytracing",
            "Traçado de raios",
            "光线追踪",
            "レイトレーシング",
        ],
    ),
    (
        "menu.value.full",
        "Full",
        ["Completas", "Voll", "Completas", "完整", "フル"],
    ),
    (
        "menu.value.reduced",
        "Reduced",
        ["Reducidas", "Reduziert", "Reduzidas", "减弱", "控えめ"],
    ),
    (
        "menu.value.unlimited",
        "Unlimited",
        ["Sin límite", "Unbegrenzt", "Sem limite", "无限制", "無制限"],
    ),
];

/// English source of a menu message, the key itself when unknown.
#[must_use]
pub fn message_source(key: &'static str) -> &'static str {
    GAME_MENU_MESSAGES
        .iter()
        .find(|(candidate, _, _)| *candidate == key)
        .map_or(key, |(_, source, _)| source)
}

#[must_use]
pub fn game_text(key: &'static str) -> TextValue {
    TextValue::Localized(LocalizedText::new(
        TextId::new(NAMESPACE, key),
        message_source(key),
    ))
}
