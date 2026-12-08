//! Every word the player shows, in Zrzur's seven languages: Arabic (first),
//! English, German, French, Spanish, Russian, Chinese (Simplified).

use crate::Strings;
use zrzur_cafe_proto::Problem;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Ar,
    En,
    De,
    Fr,
    Es,
    Ru,
    Zh,
}

pub const ALL: [Lang; 7] = [Lang::Ar, Lang::En, Lang::De, Lang::Fr, Lang::Es, Lang::Ru, Lang::Zh];

impl Lang {
    pub fn from_index(i: i32) -> Lang {
        ALL.get(i.max(0) as usize).copied().unwrap_or(Lang::Ar)
    }
    pub fn index(self) -> i32 {
        ALL.iter().position(|l| *l == self).unwrap_or(0) as i32
    }
    pub fn code(self) -> &'static str {
        ["ar", "en", "de", "fr", "es", "ru", "zh-Hans"][self.index() as usize]
    }
    pub fn from_code(code: &str) -> Option<Lang> {
        let c = code.to_ascii_lowercase();
        let c = c.split(['-', '_']).next().unwrap_or("");
        ALL.iter().copied().find(|l| l.code().split('-').next() == Some(c))
    }
    /// Each language's own name, for the picker
    pub fn name(self) -> &'static str {
        ["العربية", "English", "Deutsch", "Français", "Español", "Русский", "简体中文"][self.index() as usize]
    }
    /// From `--lang`, then the system's language; Arabic when it is none of ours
    pub fn system() -> Lang {
        for var in ["ZRZUR_LANG", "LANG", "LC_ALL"] {
            if let Some(l) = std::env::var(var).ok().as_deref().and_then(Lang::from_code) {
                return l;
            }
        }
        #[cfg(windows)]
        if let Some(l) = windows_language() {
            return l;
        }
        Lang::Ar
    }
    pub fn rtl(self) -> bool {
        self == Lang::Ar
    }
}

#[cfg(windows)]
fn windows_language() -> Option<Lang> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultLocaleName(name: *mut u16, len: i32) -> i32;
    }
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 1 {
        return None;
    }
    Lang::from_code(&String::from_utf16_lossy(&buf[..(n - 1) as usize]))
}

/// [ar, en, de, fr, es, ru, zh]
type W = [&'static str; 7];

fn pick(l: Lang, w: W) -> String {
    w[l.index() as usize].to_string()
}

pub fn strings(l: Lang) -> Strings {
    let p = |w: W| -> slint::SharedString { pick(l, w).into() };
    Strings {
        finding: p(["نبحث عن صندوق المقهى…", "Looking for the café box…", "Suche die Café-Box…", "Recherche du boîtier du café…", "Buscando la caja del café…", "Ищем сервер клуба…", "正在寻找网吧主机…"]),
        finding_hint: p([
            "الدردشة والصوت مع كل من في المقهى، على شبكة المقهى نفسها.",
            "Chat and voice with everyone in the café, on the café's own network.",
            "Chat und Sprache mit allen im Café, im Netz des Cafés.",
            "Chat et voix avec tout le café, sur le réseau du café.",
            "Chat y voz con todo el café, en la red del propio café.",
            "Чат и голос со всеми в клубе, по сети клуба.",
            "在网吧自己的局域网里，与网吧里的所有人文字和语音聊天。",
        ]),
        address: p(["أو اكتب عنوان الصندوق، مثلاً 192.168.1.10", "Or type the box's address, e.g. 192.168.1.10", "Oder Adresse der Box eingeben, z. B. 192.168.1.10", "Ou saisis l'adresse du boîtier, ex. 192.168.1.10", "O escribe la dirección de la caja, p. ej. 192.168.1.10", "Или введите адрес сервера, напр. 192.168.1.10", "或输入主机地址，例如 192.168.1.10"]),
        connect: p(["اتصال", "Connect", "Verbinden", "Connexion", "Conectar", "Подключиться", "连接"]),
        sign_in: p(["دخول", "Sign in", "Anmelden", "Se connecter", "Entrar", "Войти", "登录"]),
        new_account: p(["حساب جديد", "New account", "Neues Konto", "Nouveau compte", "Cuenta nueva", "Новый аккаунт", "新账号"]),
        name: p(["الاسم", "Name", "Name", "Nom", "Nombre", "Имя", "名字"]),
        pin: p(["الرمز السري (أرقام)", "PIN (digits)", "PIN (Ziffern)", "Code PIN (chiffres)", "PIN (números)", "PIN (цифры)", "PIN 码（数字）"]),
        pin_hint: p([
            "اختر رمزاً من 4 إلى 8 أرقام وتذكّره: حسابك محفوظ في المقهى، وتدخل به من أي جهاز.",
            "Pick a PIN of 4 to 8 digits and remember it: your account lives in the café and works on any PC here.",
            "Wähle eine PIN aus 4 bis 8 Ziffern und merke sie dir: dein Konto liegt im Café und gilt an jedem PC hier.",
            "Choisis un code de 4 à 8 chiffres et retiens-le : ton compte est gardé au café et marche sur chaque PC ici.",
            "Elige un PIN de 4 a 8 números y recuérdalo: tu cuenta se guarda en el café y sirve en cualquier PC de aquí.",
            "Придумайте PIN из 4–8 цифр и запомните его: аккаунт хранится в клубе и работает на любом ПК здесь.",
            "设置 4 到 8 位数字的 PIN 码并记住它：账号保存在网吧，在这里任何一台电脑都能用。",
        ]),
        rooms: p(["الغرف", "ROOMS", "RÄUME", "SALONS", "SALAS", "КОМНАТЫ", "房间"]),
        join: p(["انضم", "Join", "Beitreten", "Rejoindre", "Unirse", "Войти", "加入"]),
        leave: p(["مغادرة الصوت", "Leave voice", "Sprache verlassen", "Quitter la voix", "Salir de voz", "Выйти из голоса", "退出语音"]),
        mute: p(["كتم المايك", "Mute", "Stummschalten", "Couper le micro", "Silenciar", "Выкл. микрофон", "静音麦克风"]),
        deafen: p(["كتم الصوت", "Deafen", "Ton aus", "Couper le son", "Ensordecer", "Выкл. звук", "关闭声音"]),
        sign_out: p(["خروج", "Sign out", "Abmelden", "Se déconnecter", "Salir", "Выйти", "退出登录"]),
        write: p(["اكتب رسالة", "Write a message", "Nachricht schreiben", "Écrire un message", "Escribe un mensaje", "Напишите сообщение", "输入消息"]),
        in_voice: p(["في الصوت", "In voice", "Im Sprachraum", "En vocal", "En voz", "В голосе", "语音中"]),
        zero_net: p(["0 ميغا إنترنت", "0 MB internet", "0 MB Internet", "0 Mo d'internet", "0 MB de internet", "0 МБ интернета", "0 MB 流量"]),
        empty_chat: p(["لا رسائل بعد. ابدأ أنت!", "No messages yet. Say hello!", "Noch keine Nachrichten. Sag hallo!", "Pas encore de messages. Dis bonjour !", "Aún no hay mensajes. ¡Saluda!", "Сообщений пока нет. Поздоровайтесь!", "还没有消息，打个招呼吧！"]),
        reconnecting: p(["نعيد الاتصال بالصندوق…", "Reconnecting to the box…", "Verbinde neu mit der Box…", "Reconnexion au boîtier…", "Reconectando con la caja…", "Переподключаемся к серверу…", "正在重新连接主机…"]),
        other_cafe: p(["صندوق آخر", "Another box", "Andere Box", "Un autre boîtier", "Otra caja", "Другой сервер", "其他主机"]),
        close: p(["إغلاق", "Close", "Schließen", "Fermer", "Cerrar", "Закрыть", "关闭"]),
        settings: p(["الإعدادات", "Settings", "Einstellungen", "Paramètres", "Ajustes", "Настройки", "设置"]),
        language: p(["اللغة", "Language", "Sprache", "Langue", "Idioma", "Язык", "语言"]),
        guard: p(["حماية من صوت الجيران", "Neighbour guard", "Nachbarschutz", "Anti-voisins", "Filtro de vecinos", "Защита от соседей", "邻座防串音"]),
        guard_hint: p([
            "يرسل صوتك أنت فقط، لا صوت من يجلس بجانبك.",
            "Sends only your voice, not the player next to you.",
            "Sendet nur deine Stimme, nicht die des Nachbarn.",
            "N'envoie que ta voix, pas celle de ton voisin.",
            "Envía solo tu voz, no la de quien tienes al lado.",
            "Передаёт только ваш голос, а не голос соседа.",
            "只发送你的声音，不发送旁边玩家的声音。",
        ]),
        guard_off: p(["متوقفة", "Off", "Aus", "Désactivé", "Apagado", "Выкл.", "关"]),
        guard_normal: p(["عادية", "Normal", "Normal", "Normal", "Normal", "Обычная", "标准"]),
        guard_strong: p(["قوية", "Strong", "Stark", "Forte", "Fuerte", "Сильная", "强"]),
        ptt: p(["اضغط للتحدث", "Push to talk", "Push-to-Talk", "Appuyer pour parler", "Pulsar para hablar", "Рация (нажми и говори)", "按键说话"]),
        ptt_hint: p([
            "المايك يعمل فقط وأنت تضغط المفتاح. الأفضل للمقاهي المزدحمة.",
            "The mic is on only while you hold the key. Best in a busy café.",
            "Das Mikro ist nur an, solange du die Taste hältst. Am besten im vollen Café.",
            "Le micro ne marche que tant que tu tiens la touche. Idéal dans un café plein.",
            "El micro solo funciona mientras mantienes la tecla. Lo mejor en un café lleno.",
            "Микрофон работает, только пока вы держите клавишу. Лучше всего в шумном клубе.",
            "只有按住按键时麦克风才开启。人多的网吧里最好用。",
        ]),
        ptt_key: p(["المفتاح", "Key", "Taste", "Touche", "Tecla", "Клавиша", "按键"]),
        press_key: p(["اضغط مفتاحاً…", "Press a key…", "Drücke eine Taste…", "Appuie sur une touche…", "Pulsa una tecla…", "Нажмите клавишу…", "请按一个键…"]),
        mic_volume: p(["صوت المايك", "Mic volume", "Mikrofon-Lautstärke", "Volume du micro", "Volumen del micro", "Громкость микрофона", "麦克风音量"]),
        speaker_volume: p(["صوت السماعة", "Speaker volume", "Lautsprecher-Lautstärke", "Volume du son", "Volumen de salida", "Громкость звука", "扬声器音量"]),
        your_level: p(["مستوى صوتك", "Your voice level", "Deine Stimmlage", "Niveau de ta voix", "Nivel de tu voz", "Уровень вашего голоса", "你的音量"]),
        saved_on_box: p([
            "إعداداتك محفوظة في حسابك على صندوق المقهى، فتلحقك إلى أي جهاز.",
            "Your settings are kept in your account on the café box, so they follow you to any PC.",
            "Deine Einstellungen liegen in deinem Konto auf der Café-Box und folgen dir an jeden PC.",
            "Tes réglages sont gardés dans ton compte sur le boîtier du café : ils te suivent sur chaque PC.",
            "Tus ajustes se guardan en tu cuenta en la caja del café y te siguen a cualquier PC.",
            "Настройки хранятся в вашем аккаунте на сервере клуба и работают на любом ПК.",
            "你的设置保存在网吧主机上的账号里，在任何电脑上都跟着你。",
        ]),
        done: p(["تم", "Done", "Fertig", "OK", "Listo", "Готово", "完成"]),
        in_cafe: p(["في المقهى", "In the café", "Im Café", "Au café", "En el café", "В клубе", "网吧里"]),
        voice_connected: p(["متصل بالصوت", "Voice connected", "Sprache verbunden", "Vocal connecté", "Voz conectada", "Голос подключён", "语音已连接"]),
        or: p(["أو", "or", "oder", "ou", "o", "или", "或"]),
        people: p(["الأشخاص", "People", "Personen", "Personnes", "Personas", "Люди", "成员"]),
        voice: p(["الصوت", "Voice", "Sprache", "Voix", "Voz", "Голос", "语音"]),
        account: p(["الحساب", "Account", "Konto", "Compte", "Cuenta", "Аккаунт", "账号"]),
        minimize: p(["تصغير", "Minimize", "Minimieren", "Réduire", "Minimizar", "Свернуть", "最小化"]),
        maximize: p(["تكبير", "Maximize", "Maximieren", "Agrandir", "Maximizar", "Развернуть", "最大化"]),
        welcome: p(["أهلاً بك في", "Welcome to", "Willkommen im", "Bienvenue au", "Te damos la bienvenida a", "Добро пожаловать в", "欢迎来到"]),
        empty_room: p([
            "هنا بداية الغرفة. اكتب لمن في المقهى، أو ادخل صوت الغرفة من «غرف الصوت».",
            "This is the start of the room. Write to the café, or go into its voice under Voice rooms.",
            "Hier beginnt der Raum. Schreib dem Café oder geh unter Sprachräume in seine Sprache.",
            "C'est le début du salon. Écris au café, ou entre dans sa voix sous Salons vocaux.",
            "Aquí empieza la sala. Escribe al café o entra en su voz en Salas de voz.",
            "Это начало комнаты. Пишите всем в клубе или зайдите в её голос в «Голосовых комнатах».",
            "这是房间的开头。给网吧里的人发消息，或在“语音房间”里进入它的语音。",
        ]),
        text_rooms: p(["غرف الكتابة", "Text rooms", "Texträume", "Salons texte", "Salas de texto", "Текстовые комнаты", "文字房间"]),
        voice_rooms: p(["غرف الصوت", "Voice rooms", "Sprachräume", "Salons vocaux", "Salas de voz", "Голосовые комнаты", "语音房间"]),
        topic: p([
            "دردشة المقهى، على شبكته فقط",
            "The café's chat, on its own network only",
            "Der Chat des Cafés, nur im eigenen Netz",
            "Le chat du café, sur son réseau seulement",
            "El chat del café, solo en su propia red",
            "Чат клуба, только в его сети",
            "网吧聊天，仅在网吧局域网内",
        ]),
        search: p(["بحث", "Search", "Suchen", "Rechercher", "Buscar", "Поиск", "搜索"]),
        no_results: p(["لا رسائل تطابق البحث.", "No messages match.", "Keine passenden Nachrichten.", "Aucun message ne correspond.", "Ningún mensaje coincide.", "Ничего не найдено.", "没有匹配的消息。"]),
        nobody_here: p(["لا أحد هنا بعد", "Nobody here yet", "Noch niemand da", "Personne pour l'instant", "Aún no hay nadie", "Пока никого нет", "还没有人"]),
        here_now: p(["هنا الآن", "here now", "gerade da", "ici maintenant", "aquí ahora", "сейчас здесь", "人在这里"]),
        room_chat: p(["دردشة الغرفة", "Room chat", "Raum-Chat", "Chat du salon", "Chat de la sala", "Чат комнаты", "房间聊天"]),
        join_call: p(["انضم للمكالمة", "Join call", "Anruf beitreten", "Rejoindre l'appel", "Unirse a la llamada", "Присоединиться", "加入通话"]),
        voice_audio: p(["الصوت والسماعة", "Voice & audio", "Sprache & Audio", "Voix et audio", "Voz y audio", "Голос и звук", "语音与音频"]),
        devices: p(["الأجهزة", "Devices", "Geräte", "Appareils", "Dispositivos", "Устройства", "设备"]),
        input_device: p(["المايك", "Microphone", "Mikrofon", "Micro", "Micrófono", "Микрофон", "麦克风"]),
        output_device: p(["السماعة", "Speakers or headset", "Lautsprecher oder Headset", "Haut-parleurs ou casque", "Altavoces o auriculares", "Динамики или гарнитура", "扬声器或耳机"]),
        mic_test: p(["جرّب المايك", "Check mic", "Mikro testen", "Tester le micro", "Probar el micro", "Проверить микрофон", "测试麦克风"]),
        mic_test_stop: p(["أوقف التجربة", "Stop checking", "Test beenden", "Arrêter le test", "Parar la prueba", "Остановить", "停止测试"]),
        mic_test_hint: p([
            "تكلّم: تسمع نفسك كما يسمعك الآخرون، بعد كل التنقية.",
            "Talk: you hear yourself as the others do, after all the cleaning.",
            "Sprich: Du hörst dich so, wie die anderen dich hören, nach aller Filterung.",
            "Parle : tu t'entends comme les autres t'entendent, après tout le nettoyage.",
            "Habla: te oyes como te oyen los demás, después de toda la limpieza.",
            "Говорите: вы слышите себя так, как вас слышат другие, после всей очистки.",
            "说话：你会听到别人听到的自己，经过全部降噪之后。",
        ]),
        test_sound: p(["صوت تجربة", "Play test sound", "Testton abspielen", "Son de test", "Sonido de prueba", "Тестовый звук", "播放测试音"]),
        new_room: p(["غرفة جديدة", "New room", "Neuer Raum", "Nouveau salon", "Sala nueva", "Новая комната", "新建房间"]),
        new_room_hint: p([
            "غرفة صوت لك ولأصحابك. تُغلق وحدها بعد دقيقة من خروج الجميع.",
            "A voice room for you and your friends. It closes by itself a minute after everyone leaves.",
            "Ein Sprachraum für dich und deine Freunde. Er schließt sich eine Minute, nachdem alle gegangen sind.",
            "Un salon vocal pour toi et tes amis. Il se ferme tout seul une minute après le départ de tous.",
            "Una sala de voz para ti y tus amigos. Se cierra sola un minuto después de que todos salgan.",
            "Голосовая комната для вас и друзей. Закроется сама через минуту после ухода всех.",
            "为你和朋友准备的语音房间。所有人离开一分钟后自动关闭。",
        ]),
        room_name: p(["اسم الغرفة", "Room name", "Raumname", "Nom du salon", "Nombre de la sala", "Название комнаты", "房间名称"]),
        room_size: p(["كم شخصاً يدخلها", "How many can join", "Wie viele dürfen rein", "Combien peuvent entrer", "Cuántos pueden entrar", "Сколько человек", "人数上限"]),
        any: p(["بلا حد", "Any", "Beliebig", "Illimité", "Sin límite", "Без лимита", "不限"]),
        locked: p(["مقفلة", "Locked", "Gesperrt", "Verrouillé", "Cerrada", "Закрыта", "已锁定"]),
        lock_hint: p([
            "لا يدخلها أحد جديد، ومن بداخلها يبقى.",
            "Nobody new can come in; those inside stay.",
            "Niemand Neues kommt rein; wer drin ist, bleibt.",
            "Personne de nouveau n'entre ; ceux à l'intérieur restent.",
            "Nadie nuevo puede entrar; quien está dentro se queda.",
            "Новые не войдут; кто внутри — остаются.",
            "新的人无法进入，已在里面的人留下。",
        ]),
        create: p(["أنشئ وادخل", "Create and join", "Erstellen und beitreten", "Créer et rejoindre", "Crear y entrar", "Создать и войти", "创建并加入"]),
        cancel: p(["إلغاء", "Cancel", "Abbrechen", "Annuler", "Cancelar", "Отмена", "取消"]),
        lock_room: p(["اقفل الغرفة", "Lock the room", "Raum sperren", "Verrouiller le salon", "Cerrar la sala", "Закрыть вход", "锁定房间"]),
        unlock_room: p(["افتح الغرفة", "Unlock the room", "Raum öffnen", "Déverrouiller le salon", "Abrir la sala", "Открыть вход", "解锁房间"]),
        close_room: p(["إغلاق الغرفة", "Close room", "Raum schließen", "Fermer le salon", "Cerrar sala", "Закрыть комнату", "关闭房间"]),
        close_room_sure: p(["اضغط مجدداً للإغلاق", "Click again to close", "Zum Schließen erneut klicken", "Clique encore pour fermer", "Pulsa otra vez para cerrar", "Нажми ещё раз, чтобы закрыть", "再点一次以关闭"]),
        made_by: p(["أنشأها", "Made by", "Erstellt von", "Créé par", "Creada por", "Создатель:", "创建者"]),
        room_locked: p(["الغرفة مقفلة", "Room locked", "Raum gesperrt", "Salon verrouillé", "Sala cerrada", "Вход закрыт", "房间已锁定"]),
        room_full: p(["الغرفة ممتلئة", "Room full", "Raum voll", "Salon plein", "Sala llena", "Комната заполнена", "房间已满"]),
        linked_note: p([
            "هذه الغرفة متصلة بزرزور: أصحابك خارج المقهى يسمعونها ويتكلمون فيها.",
            "This room is linked with Zrzur: friends outside the café hear it and talk in it.",
            "Dieser Raum ist mit Zrzur verbunden: Freunde außerhalb des Cafés hören ihn und sprechen mit.",
            "Ce salon est relié à Zrzur : tes amis hors du café l'entendent et y parlent.",
            "Esta sala está conectada con Zrzur: tus amigos fuera del café la oyen y hablan en ella.",
            "Комната связана с Zrzur: друзья вне клуба слышат её и говорят в ней.",
            "此房间已连接 Zrzur：网吧外的朋友能听到并加入对话。",
        ]),
        from_zrzur: p(["من زرزور", "From Zrzur", "Von Zrzur", "Depuis Zrzur", "Desde Zrzur", "Из Zrzur", "来自 Zrzur"]),
    }
}

/// Does this text read right to left? Its first strong letter decides
/// (Arabic, Hebrew, Persian…), as browsers do with `dir="auto"`
pub fn reads_rtl(text: &str) -> bool {
    for c in text.chars() {
        let u = c as u32;
        if matches!(u, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF) {
            return true;
        }
        if c.is_alphabetic() {
            return false;
        }
    }
    false
}

/// The day line above the first message of a day
pub fn day(l: Lang, days_ago: i64, date: &str) -> String {
    match days_ago {
        0 => pick(l, ["اليوم", "Today", "Heute", "Aujourd'hui", "Hoy", "Сегодня", "今天"]),
        1 => pick(l, ["أمس", "Yesterday", "Gestern", "Hier", "Ayer", "Вчера", "昨天"]),
        _ => date.to_string(),
    }
}

pub fn problem(l: Lang, p: Problem) -> String {
    let w: W = match p {
        Problem::NameLength => ["الاسم من حرفين إلى 20 حرفاً.", "A name has 2 to 20 letters.", "Ein Name hat 2 bis 20 Zeichen.", "Un nom a de 2 à 20 caractères.", "Un nombre tiene de 2 a 20 caracteres.", "Имя — от 2 до 20 символов.", "名字为 2 到 20 个字符。"],
        Problem::NameLetters => ["الاسم: حروف وأرقام ومسافة و _ - . فقط.", "A name uses letters, digits, space and _ - . only.", "Ein Name besteht nur aus Buchstaben, Ziffern, Leerzeichen und _ - .", "Un nom n'utilise que lettres, chiffres, espace et _ - .", "Un nombre solo usa letras, números, espacio y _ - .", "В имени только буквы, цифры, пробел и _ - .", "名字只能包含字母、数字、空格和 _ - ."],
        Problem::PinShape => ["الرمز من 4 إلى 8 أرقام.", "A PIN has 4 to 8 digits.", "Eine PIN hat 4 bis 8 Ziffern.", "Un code PIN a de 4 à 8 chiffres.", "Un PIN tiene de 4 a 8 números.", "PIN — от 4 до 8 цифр.", "PIN 码为 4 到 8 位数字。"],
        Problem::NameTaken => ["هذا الاسم مأخوذ في هذا المقهى. اختر غيره أو ادخل به.", "That name is taken in this café. Pick another, or sign in.", "Der Name ist in diesem Café vergeben. Wähle einen anderen oder melde dich an.", "Ce nom est déjà pris dans ce café. Choisis-en un autre ou connecte-toi.", "Ese nombre ya existe en este café. Elige otro o entra.", "Это имя уже занято в клубе. Выберите другое или войдите.", "这个名字在本网吧已被使用。换一个，或直接登录。"],
        Problem::WrongNameOrPin => ["الاسم أو الرمز غير صحيح.", "Wrong name or PIN.", "Name oder PIN falsch.", "Nom ou code PIN incorrect.", "Nombre o PIN incorrecto.", "Неверное имя или PIN.", "名字或 PIN 码错误。"],
        Problem::TooManyTries => ["محاولات كثيرة. انتظر دقيقة.", "Too many tries. Wait a minute.", "Zu viele Versuche. Warte eine Minute.", "Trop d'essais. Attends une minute.", "Demasiados intentos. Espera un minuto.", "Слишком много попыток. Подождите минуту.", "尝试次数太多，请等一分钟。"],
        Problem::SessionOver => ["انتهت الجلسة. ادخل من جديد.", "Your session ended. Sign in again.", "Sitzung beendet. Melde dich neu an.", "Ta session est terminée. Reconnecte-toi.", "Tu sesión terminó. Entra de nuevo.", "Сеанс завершён. Войдите снова.", "会话已结束，请重新登录。"],
        Problem::NotSignedIn => ["خرجت من حسابك.", "You signed out.", "Du hast dich abgemeldet.", "Tu t'es déconnecté.", "Has salido.", "Вы вышли.", "你已退出登录。"],
        Problem::NoSuchRoom => ["هذه الغرفة لم تعد موجودة.", "That room is gone.", "Dieser Raum ist weg.", "Ce salon n'existe plus.", "Esa sala ya no existe.", "Этой комнаты больше нет.", "这个房间已不存在。"],
        Problem::MessageEmpty => ["الرسالة فارغة.", "The message is empty.", "Die Nachricht ist leer.", "Le message est vide.", "El mensaje está vacío.", "Сообщение пустое.", "消息为空。"],
        Problem::MessageLong => ["الرسالة طويلة جداً.", "The message is too long.", "Die Nachricht ist zu lang.", "Le message est trop long.", "El mensaje es demasiado largo.", "Сообщение слишком длинное.", "消息太长。"],
        Problem::Muted => ["صاحب المقهى كتمك الآن.", "The café owner muted you.", "Der Café-Betreiber hat dich stummgeschaltet.", "Le gérant du café t'a rendu muet.", "El dueño del café te ha silenciado.", "Администратор клуба отключил вам звук.", "网吧老板已将你禁言。"],
        Problem::Removed => ["صاحب المقهى أخرجك.", "The café owner removed you.", "Der Café-Betreiber hat dich entfernt.", "Le gérant du café t'a retiré.", "El dueño del café te ha expulsado.", "Администратор клуба удалил вас.", "网吧老板已将你移出。"],
        Problem::ElsewhereSignedIn => ["دخلت بحسابك من جهاز آخر.", "Your account signed in on another PC.", "Dein Konto hat sich an einem anderen PC angemeldet.", "Ton compte s'est connecté sur un autre PC.", "Tu cuenta entró en otro PC.", "В ваш аккаунт вошли с другого ПК.", "你的账号已在另一台电脑登录。"],
        Problem::OldApp => ["نسخة البرنامج قديمة: خذ النسخة الجديدة من صاحب المقهى.", "This app is out of date: get the new one from the café.", "Diese App ist veraltet: hol die neue vom Café.", "Cette appli est trop ancienne : prends la nouvelle au café.", "Esta app está desactualizada: pide la nueva en el café.", "Приложение устарело: возьмите новое в клубе.", "此应用版本过旧：请向网吧获取新版本。"],
        Problem::VoiceDown => ["الصوت متوقف في الصندوق الآن.", "Voice is off on the box right now.", "Sprache ist auf der Box gerade aus.", "La voix est coupée sur le boîtier.", "La voz está apagada en la caja ahora.", "Голос на сервере сейчас выключен.", "主机上的语音目前已关闭。"],
        Problem::Banned => ["هذا الحساب محظور في هذا المقهى.", "This account is banned in this café.", "Dieses Konto ist in diesem Café gesperrt.", "Ce compte est banni de ce café.", "Esta cuenta está bloqueada en este café.", "Этот аккаунт заблокирован в клубе.", "此账号已被本网吧封禁。"],
        Problem::RoomFull => ["الغرفة ممتلئة.", "That room is full.", "Der Raum ist voll.", "Ce salon est plein.", "Esa sala está llena.", "Комната заполнена.", "这个房间已满。"],
        Problem::RoomLocked => ["صاحب الغرفة قفلها.", "Its maker locked that room.", "Der Raum wurde gesperrt.", "Ce salon a été verrouillé.", "Quien la creó cerró la sala.", "Создатель закрыл вход.", "房主已锁定这个房间。"],
        Problem::TooManyRooms => ["عندك غرفة مفتوحة، أو امتلأ المقهى بالغرف. أغلق غرفتك أولاً.", "You already have a room open, or the café has too many. Close yours first.", "Du hast schon einen Raum offen, oder das Café hat zu viele. Schließe zuerst deinen.", "Tu as déjà un salon ouvert, ou le café en a trop. Ferme d'abord le tien.", "Ya tienes una sala abierta, o el café tiene demasiadas. Cierra la tuya primero.", "У вас уже есть комната, или в клубе их слишком много. Сначала закройте свою.", "你已有一个房间，或网吧房间已满。请先关闭你的房间。"],
        Problem::RoomsOff => ["صاحب المقهى أوقف إنشاء الغرف.", "The café does not let players make rooms.", "Das Café erlaubt keine eigenen Räume.", "Le café ne permet pas de créer des salons.", "El café no permite crear salas.", "Клуб не разрешает создавать комнаты.", "本网吧不允许玩家创建房间。"],
        Problem::NotYourRoom => ["هذه ليست غرفتك.", "That is not your room.", "Das ist nicht dein Raum.", "Ce n'est pas ton salon.", "Esa no es tu sala.", "Это не ваша комната.", "这不是你的房间。"],
    };
    pick(l, w)
}

pub fn cannot_reach(l: Lang, addr: &str) -> String {
    let w: W = [
        "لا نصل إلى الصندوق على {}.",
        "Cannot reach the box at {}.",
        "Box unter {} nicht erreichbar.",
        "Impossible de joindre le boîtier à {}.",
        "No se puede llegar a la caja en {}.",
        "Сервер {} недоступен.",
        "无法连接主机 {}。",
    ];
    pick(l, w).replace("{}", addr)
}

/// "System default" at the top of the device lists
pub fn system_default(l: Lang) -> String {
    pick(l, ["افتراضي النظام", "System default", "Systemstandard", "Par défaut du système", "Predeterminado del sistema", "По умолчанию", "系统默认"])
}

pub fn voice_failed(l: Lang) -> String {
    pick(
        l,
        [
            "لم نتمكن من دخول الصوت. جرّب مرة ثانية.",
            "Could not join voice. Try again.",
            "Sprache konnte nicht starten. Versuch es noch mal.",
            "Impossible de rejoindre la voix. Réessaie.",
            "No se pudo entrar en voz. Inténtalo otra vez.",
            "Не удалось подключиться к голосу. Попробуйте ещё раз.",
            "无法加入语音，请再试一次。",
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seven_languages_by_code() {
        assert_eq!(Lang::from_code("de-AT"), Some(Lang::De));
        assert_eq!(Lang::from_code("zh_CN"), Some(Lang::Zh));
        assert_eq!(Lang::from_code("ar_SY.UTF-8"), Some(Lang::Ar));
        assert_eq!(Lang::from_code("tr"), None);
        for (i, l) in ALL.iter().enumerate() {
            assert_eq!(Lang::from_index(i as i32), *l);
        }
    }

    #[test]
    fn no_language_has_an_empty_word() {
        for l in ALL {
            let s = strings(l);
            for w in [&s.finding, &s.guard, &s.ptt_hint, &s.saved_on_box, &s.zero_net, &s.pin_hint] {
                assert!(!w.is_empty(), "{l:?}");
            }
            assert!(cannot_reach(l, "1.2.3.4").contains("1.2.3.4"));
        }
    }
}
