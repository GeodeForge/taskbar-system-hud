//! The words the program shows, in English and in five more languages. The language follows Windows' display
//! language, or is English for good where a person chose that in Settings; on Linux the words stay English. The five translations were made by machine and have not yet been read
//! by a native speaker, and the program says so where a person can see it.
//!
//! Every text is looked up by its English form, so the English in the source stays readable. `{0}`, `{1}` and so on
//! mark the figures that `fill` puts in; a translation may put them in another order.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En = 0,
    Zh = 1,
    Es = 2,
    De = 3,
    Fr = 4,
    Ja = 5,
}

/// Stands in for Windows' display language, for trying the translations: en, zh, es, de, fr or ja.
pub const CHOOSE: &str = "TASKBAR_SYSTEM_HUD_LANGUAGE";

impl Lang {
    pub const ALL: [Lang; 6] = [Lang::En, Lang::Zh, Lang::Es, Lang::De, Lang::Fr, Lang::Ja];

    /// The language for a BCP 47 name such as "de-AT" or "zh-Hans-CN". Traditional Chinese has no translation, so
    /// it is not taken for simplified.
    pub fn from_tag(tag: &str) -> Option<Lang> {
        let tag = tag.trim().to_ascii_lowercase().replace('_', "-");
        let mut parts = tag.split('-');
        Some(match parts.next()? {
            "en" => Lang::En,
            "es" => Lang::Es,
            "de" => Lang::De,
            "fr" => Lang::Fr,
            "ja" => Lang::Ja,
            "zh" => {
                let rest: Vec<&str> = parts.collect();
                let has = |names: &[&str]| rest.iter().any(|p| names.contains(p));
                // "zh-Hant-CN" names the script, so the script decides; a region alone decides without one.
                let traditional = has(&["hant"]) || !has(&["hans"]) && has(&["tw", "hk", "mo"]);
                if traditional {
                    return None;
                }
                Lang::Zh
            }
            _ => return None,
        })
    }

    pub fn tr(self, en: &'static str) -> &'static str {
        if self == Lang::En {
            return en;
        }
        match index().get(en) {
            Some(&row) => TABLE[row][self as usize],
            None => en,
        }
    }

    /// The text with its figures put in. Only the text itself is searched for their places: a figure can be a name that a
    /// person typed, with braces of its own.
    pub fn fill(self, en: &'static str, figures: &[&dyn Display]) -> String {
        let (mut filled, mut rest) = (String::new(), self.tr(en));
        while let Some(at) = rest.find('{') {
            let (before, place) = rest.split_at(at);
            filled += before;
            let figure = place[1..].split_once('}').and_then(|(n, after)| Some((figures.get(n.parse::<usize>().ok()?)?, after)));
            rest = match figure {
                Some((figure, after)) => {
                    filled += &figure.to_string();
                    after
                }
                None => {
                    filled.push('{');
                    &place[1..]
                }
            };
        }
        filled + rest
    }

    /// The font for windows and notes: Segoe UI has no Chinese or Japanese letters, and these are the faces that
    /// Windows itself uses for them.
    #[cfg(windows)]
    pub fn face(self) -> &'static str {
        match self {
            Lang::Zh => "Microsoft YaHei UI",
            Lang::Ja => "Yu Gothic UI",
            _ => "Segoe UI",
        }
    }

    /// The locale that DirectWrite is given, so that it picks Chinese or Japanese forms of the shared characters.
    #[cfg(windows)]
    pub fn locale(self) -> &'static str {
        ["en-us", "zh-cn", "es-es", "de-de", "fr-fr", "ja-jp"][self as usize]
    }

    /// A short line saying that the words were translated by machine, or nothing in English.
    #[cfg(windows)]
    pub fn machine_note(self) -> &'static str {
        if self == Lang::En {
            ""
        } else {
            self.tr(MACHINE)
        }
    }
}

pub const MACHINE: &str = "Translated by machine and not yet checked by a native speaker.";

/// Saved as 1 when the words are to be English whatever Windows is set to.
pub const ENGLISH: crate::Name = name!("English");

/// The place in `Lang::ALL` of the language in use, or more than there are until it is known. A test has one of its own.
#[cfg(not(test))]
mod kept {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NOW: AtomicUsize = AtomicUsize::new(usize::MAX);
    pub fn get() -> usize {
        NOW.load(Ordering::SeqCst)
    }
    pub fn set(now: usize) {
        NOW.store(now, Ordering::SeqCst);
    }
}
#[cfg(test)]
pub mod kept {
    use std::cell::Cell;
    thread_local! {
        static NOW: Cell<usize> = const { Cell::new(usize::MAX) };
        /// What Windows' display language is for this test.
        pub static WINDOWS: Cell<Option<super::Lang>> = const { Cell::new(None) };
    }
    pub fn get() -> usize {
        NOW.get()
    }
    pub fn set(now: usize) {
        NOW.set(now);
    }
}

/// The language the words are in now.
pub fn current() -> Lang {
    Lang::ALL.get(kept::get()).copied().unwrap_or_else(|| {
        let now = decide();
        kept::set(now as usize);
        now
    })
}

/// Looks again which language is chosen. Whether it is another one than before.
#[cfg(windows)]
pub fn reload() -> bool {
    let before = current();
    kept::set(decide() as usize);
    current() != before
}

/// Whether the person chose English in Settings.
pub fn english_chosen() -> bool {
    // A test without settings of its own does not follow those of the person at this computer.
    #[cfg(all(test, windows))]
    if crate::trial::none() {
        return false;
    }
    crate::read_number(crate::OWN_KEY, ENGLISH) == Some(1)
}

fn decide() -> Lang {
    if english_chosen() {
        return Lang::En;
    }
    #[cfg(test)]
    if let Some(windows) = kept::WINDOWS.get() {
        return windows;
    }
    let chosen = std::env::var(CHOOSE).ok().and_then(|t| Lang::from_tag(&t));
    chosen.or_else(windows_language).unwrap_or(Lang::En)
}

pub fn tr(en: &'static str) -> &'static str {
    current().tr(en)
}

pub fn fill(en: &'static str, figures: &[&dyn Display]) -> String {
    current().fill(en, figures)
}

/// Every text on a button, a heading or in a question that shares readings, lets others wake this computer or deletes
/// from the log. Until a native reader has checked the translations they stand with the English under them, by `safe` and
/// `safe_question`.
#[cfg(windows)]
pub const SAFETY: [&str; 17] = [
    "Share these meters",
    "&Let them wake this computer from sleep",
    "Clear the archive",
    "Delete every day in the archive? This cannot be undone.",
    "1 day in the archive is older than the time you chose. If you go on, it will be deleted, at the latest on the next day that the meters run.\n\nDo you want to go on and delete it? If you choose No, nothing is changed.",
    "{0} days in the archive are older than the time you chose. If you go on, they will be deleted, at the latest on the next day that the meters run.\n\nDo you want to go on and delete them? If you choose No, nothing is changed.",
    "A folder for days of your log cannot be reached now, so the program cannot count the days in it. If you go on, every day that is older than the time you chose will be deleted, also in that folder once it can be reached again.\n\nDo you want to go on? If you choose No, nothing is changed.",
    "Do you want to delete your log as well?\n\nYes: every day of the log is deleted for good, including the days in the archive, the folder where finished days are kept.\n\nNo: the log stays in {0}. If you install the meters again later, they can show it.",
    "Share these meters even while nobody is signed in? There is no password: anybody who can reach {0} can read them at any hour.\n\nYes: a small Windows service is added to this computer. A service is a program that runs in the background. After a restart, and whenever these meters are closed, this one shares the main readings at {0}. It shares the meters and the temperatures that you show now. If you later hide one of them, the service goes on sharing it until you remove the service and add it again. It does not share the power used, waiting updates, the health of the disks, the wear of the battery, the top speed or what you have watched. Windows will ask for your approval once.\n\nNo: nothing is added.",
    "Remove the service that shares these meters while nobody is signed in?\n\nYes: the service, its program file and its firewall rule are removed. Windows will ask for your approval. After that, your other computers get no readings from this one while nobody is signed in.\n\nNo: the service stays as it is.",
    "The service that shares these meters while nobody is signed in still uses {0}. Do you want to move it to {1}?\n\nYes: it shares them only at {1}. Windows will ask for your approval.\n\nNo: the service stays at {0}. It then shares them there at any hour, also while you are signed in. You can remove it in the meters' menu.",
    "You have stopped sharing these meters with other computers. But the service that you added for the time when nobody is signed in still shares them at {0}. It runs in the background, apart from the meters. Do you want to remove that service too?\n\nYes: the service, its program file and its firewall rule are removed, and nothing is shared any more. Windows will ask for your approval.\n\nNo: the service stays. It then shares them at {0} at any hour, also while you are signed in. You can remove it later in the meters' menu.",
    "The service that shares these meters while nobody is signed in is still version {0}. Do you want to update it to version {1}?\n\nYes: it is updated and goes on sharing at {2}. Windows will ask for your approval.\n\nNo: version {0} stays and goes on sharing. The meters' menu says that it is older. To update it later:\n1. Remove it there.\n2. Add it again.",
    "The service that shares these meters while nobody is signed in was not removed. Do you want to remove the meters without it?\n\nYes: the meters are removed and the service stays. It goes on sharing this computer's readings with anybody who can reach its address.\n\nNo: nothing more is removed, and you can try again.",
    "Two services were not removed: the CPU temperature service, and the service that shares these meters while nobody is signed in. Do you want to remove the meters without them?\n\nYes: the meters are removed and both services stay. The CPU temperature service serves everyone who uses this computer. The other one goes on sharing this computer's readings with anybody who can reach its address.\n\nNo: nothing is removed, and you can try again.",
    "The service that shares these meters while nobody is signed in still uses {0}. This computer does not have the address {2} at the moment. Do you want to move the service to {1} anyway?\n\nYes: it stops sharing them at {0}. It shares them at {1} once this computer has that address, for example after a VPN connects. Windows will ask for your approval.\n\nNo: the service stays at {0}. It then shares them there at any hour, also while you are signed in. You can remove it in the meters' menu.",
    "The service that shared these meters while nobody is signed in is removed, so it no longer shares anything. Its program file is still on this computer, and perhaps its firewall rule too. These two parts share nothing. Do you want to remove the meters anyway?\n\nYes: the meters are removed and these parts stay. How to remove them by hand is at github.com/GeodeForge/taskbar-system-hud, under \"While nobody is signed in\".\n\nNo: nothing more is removed, and you can try again.",
];

#[cfg(windows)]
impl Lang {
    /// The words of a button or a heading, with the English on a line of its own under a translation. Only the
    /// translation has the key mark.
    pub fn safe(self, en: &'static str) -> String {
        if self == Lang::En { en.into() } else { format!("{}\n{}", self.tr(en), en.replace('&', "")) }
    }

    /// A question, with the English of all of it under a translation.
    pub fn safe_question(self, en: &'static str, figures: &[&dyn Display]) -> String {
        let said = self.fill(en, figures);
        if self == Lang::En { said } else { format!("{said}\n\n{}", Lang::En.fill(en, figures)) }
    }
}

#[cfg(windows)]
pub fn safe(en: &'static str) -> String {
    current().safe(en)
}

#[cfg(windows)]
pub fn safe_question(en: &'static str, figures: &[&dyn Display]) -> String {
    current().safe_question(en, figures)
}

/// The log's note about the network, such as "Wi-Fi · Home · Intel Wi-Fi 6", with the kinds of connection in the
/// window's language. The network's and the device's own names are left as they are.
#[cfg(windows)]
pub fn connection(note: &str) -> String {
    if note == "Not connected" {
        return tr("Not connected").into();
    }
    let kinds = ["Ethernet", "Wi-Fi", "Mobile", "Other"];
    let each = note.split(" + ").map(|link| match link.split_once(" \u{b7} ") {
        Some((kind, rest)) => match kinds.iter().find(|k| **k == kind) {
            Some(k) => format!("{} \u{b7} {rest}", tr(k)),
            None => link.to_string(),
        },
        None => link.to_string(),
    });
    each.collect::<Vec<_>>().join(" + ")
}

/// The display language: the first in the person's list, when it has a translation. Another display language is shown
/// in English, even when a language further down the list has one.
#[cfg_attr(unix, allow(dead_code))]
pub fn pick(list: &[&str]) -> Lang {
    list.iter().find(|n| !n.is_empty()).and_then(|n| Lang::from_tag(n)).unwrap_or(Lang::En)
}

#[cfg(windows)]
fn windows_language() -> Option<Lang> {
    use windows::core::PWSTR;
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut count, mut size) = (0u32, 0u32);
    unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut size) }.ok()?;
    let mut names = vec![0u16; size as usize];
    unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, Some(PWSTR(names.as_mut_ptr())), &mut size) }
        .ok()?;
    let names = String::from_utf16_lossy(&names);
    Some(pick(&names.split('\0').collect::<Vec<_>>()))
}

/// Linux's command-line messages stay English.
#[cfg(unix)]
fn windows_language() -> Option<Lang> {
    None
}

fn index() -> &'static HashMap<&'static str, usize> {
    static INDEX: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    INDEX.get_or_init(|| TABLE.iter().enumerate().map(|(i, row)| (row[0], i)).collect())
}

/// English, Chinese (simplified), Spanish, German, French, Japanese.
pub const TABLE: &[[&str; 6]] = &[
    // The menu on the meters.
    [
        "Windows did not save that setting, so nothing was changed. Please try again.",
        "Windows 未能保存该设置，因此没有做任何更改。请重试。",
        "Windows no guardó esa opción, así que no se cambió nada. Inténtelo de nuevo.",
        "Windows hat diese Einstellung nicht gespeichert, daher wurde nichts geändert. Bitte versuchen Sie es erneut.",
        "Windows n'a pas enregistré ce paramètre, donc rien n'a été modifié. Veuillez réessayer.",
        "Windows がこの設定を保存できなかったため、何も変更されていません。もう一度お試しください。",
    ],
    [
        "Remove the CPU temperature service (Windows asks for approval)",
        "删除 CPU 温度服务（Windows 会请求批准）",
        "Quitar el servicio de temperatura de la CPU (Windows pide permiso)",
        "CPU-Temperaturdienst entfernen (Windows fragt nach Zustimmung)",
        "Supprimer le service de température du processeur (Windows demande votre accord)",
        "CPU 温度サービスを削除する (Windows が承認を求めます)",
    ],
    [
        "Get the CPU temperature (Windows asks for approval)",
        "获取 CPU 温度（Windows 会请求批准）",
        "Obtener la temperatura de la CPU (Windows pide permiso)",
        "CPU-Temperatur anzeigen (Windows fragt nach Zustimmung)",
        "Obtenir la température du processeur (Windows demande votre accord)",
        "CPU 温度を表示する (Windows が承認を求めます)",
    ],
    [
        "Get the CPU temperature (opens a web page)",
        "获取 CPU 温度（打开网页）",
        "Obtener la temperatura de la CPU (abre una página web)",
        "CPU-Temperatur anzeigen (öffnet eine Webseite)",
        "Obtenir la température du processeur (ouvre une page web)",
        "CPU 温度を表示する (Web ページを開きます)",
    ],
    ["Temperature", "温度", "Temperatura", "Temperatur", "Température", "温度"],
    ["Off", "不显示", "Desactivada", "Aus", "Désactivée", "オフ"],
    ["Show graphs", "显示图表", "Mostrar gráficos", "Diagramme anzeigen", "Afficher les graphiques", "グラフを表示"],
    [
        "Show top speed on the Net meter (checked {0})",
        "在 Net 仪表上显示最高网速（{0}检测一次）",
        "Mostrar la velocidad máxima en el medidor Net (se comprueba {0})",
        "Höchstgeschwindigkeit in der Net-Anzeige zeigen (Messung {0})",
        "Afficher le débit maximal sur le compteur Net (vérifié {0})",
        "Net メーターに最高速度を表示 ({0}測定)",
    ],
    [
        "Check the top speed now (uses up to 150 MB of data)",
        "立即检测最高网速（最多使用 150 MB 流量）",
        "Comprobar la velocidad máxima ahora (usa hasta 150 MB de datos)",
        "Höchstgeschwindigkeit jetzt messen (verbraucht bis zu 150 MB Daten)",
        "Vérifier le débit maximal maintenant (utilise jusqu'à 150 MB de données)",
        "今すぐ最高速度を測定 (最大 150 MB のデータを使用)",
    ],
    ["Show logs", "显示日志", "Mostrar registros", "Protokolle anzeigen", "Afficher les journaux", "ログを表示"],
    ["Settings", "设置", "Configuración", "Einstellungen", "Paramètres", "設定"],
    ["Start when I sign in", "登录时启动", "Iniciar cuando inicio sesión", "Beim Anmelden starten", "Démarrer quand j'ouvre ma session", "サインイン時に起動"],
    [
        "Install and start when I sign in",
        "安装并在登录时启动",
        "Instalar e iniciar cuando inicio sesión",
        "Installieren und beim Anmelden starten",
        "Installer et démarrer quand j'ouvre ma session",
        "インストールしてサインイン時に起動",
    ],
    ["Close the meters", "关闭仪表", "Cerrar los medidores", "Anzeigen schließen", "Fermer les compteurs", "メーターを閉じる"],
    [
        "Windows did not open that window. Please try again.",
        "Windows 未能打开该窗口。请重试。",
        "Windows no abrió esa ventana. Inténtelo de nuevo.",
        "Windows hat dieses Fenster nicht geöffnet. Bitte versuchen Sie es erneut.",
        "Windows n'a pas ouvert cette fenêtre. Veuillez réessayer.",
        "Windows がそのウィンドウを開けませんでした。もう一度お試しください。",
    ],
    ["every hour", "每小时", "cada hora", "jede Stunde", "toutes les heures", "1 時間ごとに"],
    ["every minute", "每分钟", "cada minuto", "jede Minute", "toutes les minutes", "1 分ごとに"],
    ["every {0} hours", "每 {0} 小时", "cada {0} horas", "alle {0} Stunden", "toutes les {0} heures", "{0} 時間ごとに"],
    ["every {0} minutes", "每 {0} 分钟", "cada {0} minutos", "alle {0} Minuten", "toutes les {0} minutes", "{0} 分ごとに"],
    // The settings window.
    [
        "Taskbar System HUD settings",
        "Taskbar System HUD 设置",
        "Configuración de Taskbar System HUD",
        "Taskbar System HUD – Einstellungen",
        "Paramètres de Taskbar System HUD",
        "Taskbar System HUD の設定",
    ],
    ["Top speed", "最高网速", "Velocidad máxima", "Höchstgeschwindigkeit", "Débit maximal", "最高速度"],
    [
        "&Show the top speed on the Net meter",
        "在 Net 仪表上显示最高网速(&S)",
        "&Mostrar la velocidad máxima en el medidor Net",
        "Höchstgeschwindigkeit in der Net-Anzeige &zeigen",
        "A&fficher le débit maximal sur le compteur Net",
        "Net メーターに最高速度を表示する(&S)",
    ],
    ["&Check it every", "检测间隔(&C)", "&Comprobar cada", "M&essen alle", "&Vérifier toutes les", "測定の間隔(&C)"],
    ["&hours", "小时(&H)", "&horas", "&Stunden", "&heures", "時間(&H)"],
    ["&minutes", "分钟(&M)", "m&inutos", "&Minuten", "&minutes", "分(&M)"],
    ["Logs", "日志", "Registros", "Protokolle", "Journaux", "ログ"],
    [
        "&Keep a log of the readings",
        "记录读数日志(&K)",
        "Re&gistrar las lecturas",
        "Mess&werte protokollieren",
        "&Tenir un journal des mesures",
        "測定値のログを記録する(&K)",
    ],
    ["Ke&ep each day for", "日志保留时长(&E)", "Cons&ervar durante", "Auf&bewahren für", "Garder &pendant", "保存期間(&E)"],
    ["&days", "天(&D)", "&días", "&Tage", "&jours", "日(&D)"],
    ["m&onths", "个月(&O)", "me&ses", "Mo&nate", "m&ois", "か月(&O)"],
    ["&years", "年(&Y)", "&años", "&Jahre", "a&nnées", "年(&Y)"],
    ["Folder", "文件夹", "Carpeta", "Ordner", "Dossier", "フォルダー"],
    ["Chan&ge", "更改(&G)", "Cam&biar", "Än&dern", "Chan&ger", "変更(&G)"],
    [
        "This folder cannot be reached now. Finished days stay on this computer and move there once it can be reached.",
        "现在无法访问此文件夹。已结束日期的日志会留在这台电脑上，等可以访问时再移到那里。",
        "Ahora no se puede acceder a esta carpeta. Los días terminados se quedan en este equipo y pasarán a ella cuando se pueda.",
        "Dieser Ordner ist gerade nicht erreichbar. Fertige Tage bleiben auf diesem Computer, bis sie dorthin verschoben werden können.",
        "Ce dossier est inaccessible pour l'instant. Les jours terminés restent sur cet ordinateur et iront dans ce dossier dès qu'il sera accessible.",
        "このフォルダーには今アクセスできません。終わった日のログはこのコンピューターに残り、アクセスできるようになるとそこへ移ります。",
    ],
    [
        "Where to keep finished days of the log",
        "已结束日期的日志保存在哪里",
        "Dónde guardar los días terminados del registro",
        "Wo fertige Tage des Protokolls aufbewahrt werden",
        "Où garder les jours terminés du journal",
        "終わった日のログを保存する場所",
    ],
    [
        "The program could not write to that folder. Please choose another one.",
        "程序无法写入该文件夹。请选择另一个文件夹。",
        "El programa no pudo escribir en esa carpeta. Elija otra.",
        "Das Programm konnte nicht in diesen Ordner schreiben. Bitte wählen Sie einen anderen.",
        "Le programme n'a pas pu écrire dans ce dossier. Veuillez en choisir un autre.",
        "そのフォルダーには書き込めませんでした。別のフォルダーを選んでください。",
    ],
    [
        "Please type a number from {0} to {1}.",
        "请输入 {0} 到 {1} 之间的数字。",
        "Escriba un número del {0} al {1}.",
        "Bitte geben Sie eine Zahl von {0} bis {1} ein.",
        "Veuillez saisir un nombre de {0} à {1}.",
        "{0} から {1} までの数字を入力してください。",
    ],
    [
        "Please type a temperature from {0} to {1}, or leave it empty.",
        "请输入 {0} 到 {1} 之间的温度，或留空。",
        "Escriba una temperatura de {0} a {1}, o déjela vacía.",
        "Bitte geben Sie eine Temperatur von {0} bis {1} ein, oder lassen Sie das Feld leer.",
        "Veuillez saisir une température de {0} à {1}, ou laisser la case vide.",
        "{0} から {1} までの温度を入力するか、空のままにしてください。",
    ],
    [
        "Your log was set to keep days for more than ten years. Ten years is now the longest, so it keeps them for ten.",
        "你的日志原来设为保留十年以上。现在最长只能保留十年，因此保留时长已改为十年。",
        "Su registro estaba configurado para conservar los días más de diez años. Ahora el máximo es de diez años, así que los conserva durante diez.",
        "Ihr Protokoll sollte Tage länger als zehn Jahre behalten. Jetzt sind höchstens zehn Jahre möglich, daher behält es sie zehn Jahre.",
        "Votre journal devait garder les jours pendant plus de dix ans. La durée la plus longue est maintenant de dix ans. Il les garde donc pendant dix ans.",
        "ログは 10 年より長く保存する設定になっていました。今は 10 年が最長のため、10 年間保存します。",
    ],
    ["L&anguage", "语言(&A)", "Idi&oma", "Spr&ache", "L&angue", "言語(&A)"],
    ["Same as Windows", "与 Windows 相同", "Igual que Windows", "Wie Windows", "Comme Windows", "Windows と同じ"],
    ["Clear the archive", "清空存档", "Borrar lo archivado", "Archiv leeren", "Vider l'archive", "アーカイブを空にする"],
    [
        "Delete every day in the archive? This cannot be undone.",
        "删除存档中每一天的日志？此操作无法撤消。",
        "¿Borrar todos los días archivados? No se puede deshacer.",
        "Alle Tage im Archiv löschen? Das kann nicht rückgängig gemacht werden.",
        "Supprimer tous les jours de l'archive ? Cette action est irréversible.",
        "アーカイブにあるすべての日のログを削除しますか? 元に戻すことはできません。",
    ],
    [
        "Some days in the archive could not be deleted. Please try again.",
        "存档中有些日期的日志无法删除。请重试。",
        "Algunos días archivados no se pudieron borrar. Vuelva a intentarlo.",
        "Einige Tage im Archiv konnten nicht gelöscht werden. Bitte versuchen Sie es erneut.",
        "Certains jours de l'archive n'ont pas pu être supprimés. Veuillez réessayer.",
        "アーカイブにあるログのうち、一部の日を削除できませんでした。もう一度お試しください。",
    ],
    [
        "1 day in the archive is older than the time you chose. If you go on, it will be deleted, at the latest on the next day that the meters run.\n\nDo you want to go on and delete it? If you choose No, nothing is changed.",
        "存档中有 1 天的日志已超过你选择的保留时长。如果继续，它将被删除，最迟在仪表下次运行的那天删除。\n\n要继续并删除它吗？如果选择“否”，则不做任何更改。",
        "1 día archivado es más antiguo que el tiempo que eligió. Si continúa, se borrará, a más tardar el próximo día en que funcionen los medidores.\n\n¿Desea continuar y borrarlo? Si elige No, no se cambia nada.",
        "1 Tag im Archiv ist älter als die Zeit, die Sie gewählt haben. Wenn Sie fortfahren, wird er gelöscht, spätestens am nächsten Tag, an dem die Anzeigen laufen.\n\nMöchten Sie fortfahren und ihn löschen? Wenn Sie „Nein“ wählen, wird nichts geändert.",
        "1 jour de l'archive dépasse la durée que vous avez choisie. Si vous continuez, il sera supprimé, au plus tard le prochain jour où les compteurs fonctionneront.\n\nVoulez-vous continuer et le supprimer ? Si vous choisissez Non, rien n'est modifié.",
        "アーカイブに、選んだ期間より古いログが 1 日分あります。続けると、そのログは遅くともメーターが次に動く日に削除されます。\n\n続けて削除しますか? [いいえ] を選ぶと、何も変更されません。",
    ],
    [
        "{0} days in the archive are older than the time you chose. If you go on, they will be deleted, at the latest on the next day that the meters run.\n\nDo you want to go on and delete them? If you choose No, nothing is changed.",
        "存档中有 {0} 天的日志已超过你选择的保留时长。如果继续，它们将被删除，最迟在仪表下次运行的那天删除。\n\n要继续并删除它们吗？如果选择“否”，则不做任何更改。",
        "{0} días archivados son más antiguos que el tiempo que eligió. Si continúa, se borrarán, a más tardar el próximo día en que funcionen los medidores.\n\n¿Desea continuar y borrarlos? Si elige No, no se cambia nada.",
        "{0} Tage im Archiv sind älter als die Zeit, die Sie gewählt haben. Wenn Sie fortfahren, werden sie gelöscht, spätestens am nächsten Tag, an dem die Anzeigen laufen.\n\nMöchten Sie fortfahren und sie löschen? Wenn Sie „Nein“ wählen, wird nichts geändert.",
        "{0} jours de l'archive dépassent la durée que vous avez choisie. Si vous continuez, ils seront supprimés, au plus tard le prochain jour où les compteurs fonctionneront.\n\nVoulez-vous continuer et les supprimer ? Si vous choisissez Non, rien n'est modifié.",
        "アーカイブに、選んだ期間より古いログが {0} 日分あります。続けると、それらのログは遅くともメーターが次に動く日に削除されます。\n\n続けて削除しますか? [いいえ] を選ぶと、何も変更されません。",
    ],
    [
        "A folder for days of your log cannot be reached now, so the program cannot count the days in it. If you go on, every day that is older than the time you chose will be deleted, also in that folder once it can be reached again.\n\nDo you want to go on? If you choose No, nothing is changed.",
        "现在无法访问一个用于存放日志的文件夹，因此程序无法统计其中的天数。如果继续，所有超过你选择的保留时长的日志都将被删除；该文件夹中超过此时长的日志，也会在可以重新访问该文件夹时被删除。\n\n要继续吗？如果选择“否”，则不做任何更改。",
        "Ahora no se puede acceder a una carpeta para los días de su registro, así que el programa no puede contar los que hay en ella. Si continúa, se borrarán todos los días más antiguos que el tiempo que eligió, también los de esa carpeta cuando se pueda acceder a ella de nuevo.\n\n¿Desea continuar? Si elige No, no se cambia nada.",
        "Ein Ordner für Tage Ihres Protokolls ist gerade nicht erreichbar, daher kann das Programm die Tage darin nicht zählen. Wenn Sie fortfahren, werden alle Tage gelöscht, die älter sind als die Zeit, die Sie gewählt haben, auch die in diesem Ordner, sobald er wieder erreichbar ist.\n\nMöchten Sie fortfahren? Wenn Sie „Nein“ wählen, wird nichts geändert.",
        "Un dossier destiné aux jours de votre journal est inaccessible pour l'instant : le programme ne peut donc pas compter les jours qui s'y trouvent. Si vous continuez, tous les jours qui dépassent la durée que vous avez choisie seront supprimés, y compris ceux de ce dossier dès qu'il sera de nouveau accessible.\n\nVoulez-vous continuer ? Si vous choisissez Non, rien n'est modifié.",
        "ログの日を入れるフォルダーに今アクセスできないため、その中の日数を数えられません。続けると、選んだ期間より古いログはすべて削除されます。そのフォルダーの中にある、選んだ期間より古いログも、再びアクセスできるようになると削除されます。\n\n続けますか? [いいえ] を選ぶと、何も変更されません。",
    ],
    [
        "&Record the name of the network, such as your Wi-Fi",
        "记录网络的名称，例如你的 WLAN(&R)",
        "Registrar el nombre de la red, como el de su &Wi-Fi",
        "Namen des Netzwerks aufze&ichnen, z. B. Ihres WLANs",
        "&Enregistrer le nom du réseau, par exemple votre Wi-Fi",
        "ネットワーク名 (Wi-Fi など) を記録する(&R)",
    ],
    [
        "Please type this computer's own address and a port, such as 100.64.0.5:8770, or leave it empty.",
        "请输入这台电脑自己的地址和端口，例如 100.64.0.5:8770，或留空。",
        "Escriba la dirección propia de este equipo y un puerto, como 100.64.0.5:8770, o déjela vacía.",
        "Bitte geben Sie die eigene Adresse dieses Computers und einen Port ein, zum Beispiel 100.64.0.5:8770, oder lassen Sie das Feld leer.",
        "Veuillez saisir l'adresse de cet ordinateur et un port, comme 100.64.0.5:8770, ou laisser la case vide.",
        "このコンピューター自身のアドレスとポート (例: 100.64.0.5:8770) を入力するか、空のままにしてください。",
    ],
    [
        "Type this computer's own address and a port, such as 100.64.0.5:8770. Everybody who can reach it can read these meters. Windows may ask you to allow it. Leave it empty to share nothing.",
        "请输入这台电脑自己的地址和端口，例如 100.64.0.5:8770。能访问它的人都能读取这些仪表。Windows 可能会请你允许。留空则不共享。",
        "Escriba la dirección de este equipo y un puerto, como 100.64.0.5:8770. Quien tenga acceso puede leer estos medidores. Windows puede pedir permiso. Déjela vacía para no compartir nada.",
        "Eigene Adresse dieses Computers und ein Port, z. B. 100.64.0.5:8770. Jeder, der sie erreichen kann, kann diese Anzeigen lesen. Windows bittet vielleicht um Erlaubnis. Leer lassen, um nichts zu teilen.",
        "Saisissez l'adresse de cet ordinateur et un port, comme 100.64.0.5:8770, ou rien pour ne pas partager. Toute personne qui y a accès peut lire ces compteurs. Windows peut demander votre accord.",
        "このコンピューター自身のアドレスとポートを入力します (例: 100.64.0.5:8770)。そこに接続できる人はだれでも、このメーターを読み取れます。Windows が許可を求めることがあります。共有しない場合は空のままにします。",
    ],
    ["Computers", "电脑", "Equipos", "Computer", "Ordinateurs", "コンピューター"],
    ["This com&puter", "这台电脑(&P)", "Este e&quipo", "Dieser &Computer", "Cet ordinate&ur", "このコンピューター(&P)"],
    ["Alerts", "提醒", "Alertas", "Hinweise", "Alertes", "通知"],
    [
        "{0} has not answered for {1}. Its battery was at {2}% when it last answered.",
        "{0} 已有 {1}没有响应。最后一次响应时，它的电池电量为 {2}%。",
        "{0} no responde desde hace {1}. Su batería estaba al {2}% la última vez que respondió.",
        "{0} antwortet seit {1} nicht. Bei der letzten Antwort stand der Akku bei {2} %.",
        "{0} ne répond plus depuis {1}. Sa batterie était à {2} % lors de sa dernière réponse.",
        "{0} が {1}応答していません。最後に応答したときのバッテリー残量は {2}% でした。",
    ],
    [
        "{0} has not answered for {1}.",
        "{0} 已有 {1}没有响应。",
        "{0} no responde desde hace {1}.",
        "{0} antwortet seit {1} nicht.",
        "{0} ne répond plus depuis {1}.",
        "{0} が {1}応答していません。",
    ],
    [
        "{0}: less than {3}% of drive {1} is free ({2} left).",
        "{0}：驱动器 {1} 的可用空间不足 {3}%（剩余 {2}）。",
        "{0}: queda libre menos del {3}% de la unidad {1} (quedan {2}).",
        "{0}: Auf Laufwerk {1} sind weniger als {3} % frei (noch {2}).",
        "{0} : moins de {3} % d'espace libre sur le lecteur {1} (il reste {2}).",
        "{0}: ドライブ {1} の空き容量が {3}% 未満です (残り {2})。",
    ],
    [
        "{0}: drive {1} has less than {3} GB free ({2} left).",
        "{0}：驱动器 {1} 的可用空间不足 {3} GB（剩余 {2}）。",
        "{0}: la unidad {1} tiene menos de {3} GB libres (quedan {2}).",
        "{0}: Laufwerk {1} hat weniger als {3} GB frei (noch {2}).",
        "{0} : moins de {3} GB d'espace libre sur le lecteur {1} (il reste {2}).",
        "{0}: ドライブ {1} の空き容量が {3} GB 未満です (残り {2})。",
    ],
    [
        "{0}: drive {1} has less than {3}% and less than {4} GB free ({2} left).",
        "{0}：驱动器 {1} 的可用空间不足 {3}% 且不足 {4} GB（剩余 {2}）。",
        "{0}: la unidad {1} tiene menos del {3}% y menos de {4} GB libres (quedan {2}).",
        "{0}: Laufwerk {1} hat weniger als {3} % und weniger als {4} GB frei (noch {2}).",
        "{0} : moins de {3} % et moins de {4} GB d'espace libre sur le lecteur {1} (il reste {2}).",
        "{0}: ドライブ {1} の空き容量が {3}% 未満で、{4} GB も下回っています (残り {2})。",
    ],
    ["Drive limits", "驱动器空间限值", "Límites de unidad", "Laufwerksgrenzen", "Limites des lecteurs", "空き容量の下限"],
    [
        "You get a warning when a drive has less free space than this. With \"or\", it has to be below one of the two limits. With \"and\", it has to be below both. Type 0 to leave a limit out.",
        "驱动器的可用空间低于此处的限值时，你会收到警告。选“或”时，低于其中一个限值即会警告。选“且”时，两个限值都低于才会警告。填 0 表示不使用该限值。",
        "Recibe una advertencia cuando una unidad tiene menos espacio libre que este. Con \"o\", tiene que estar por debajo de uno de los dos límites. Con \"y\", tiene que estar por debajo de ambos. Escriba 0 para omitir un límite.",
        "Sie bekommen eine Warnung, wenn auf einem Laufwerk weniger frei ist als hier angegeben. Bei „oder“ muss eine der beiden Grenzen unterschritten sein, bei „und“ beide. Mit 0 zählt eine Grenze nicht.",
        "Vous recevez un avertissement quand un lecteur a moins d'espace libre que cela. Avec « ou », il suffit de passer sous l'une des deux limites. Avec « et », il faut passer sous les deux. Saisissez 0 pour ignorer une limite.",
        "ドライブの空き容量がこの値より少なくなると、警告が出ます。「または」では、2 つの下限のどちらか一方を下回ったときです。「かつ」では、両方を下回ったときです。使わない下限には 0 を入力します。",
    ],
    ["or", "或", "o", "oder", "ou", "または"],
    ["and", "且", "y", "und", "et", "かつ"],
    ["{0}: the RAID {1} is missing a disk.", "{0}：RAID {1} 缺少一块磁盘。", "{0}: al RAID {1} le falta un disco.", "{0}: Dem RAID {1} fehlt ein Datenträger.", "{0} : il manque un disque au RAID {1}.", "{0}: RAID {1} のディスクが 1 台足りません。"],
    ["{0}: the RAID {1} is not running.", "{0}：RAID {1} 未运行。", "{0}: el RAID {1} no funciona.", "{0}: Das RAID {1} läuft nicht.", "{0} : le RAID {1} ne fonctionne pas.", "{0}: RAID {1} が動作していません。"],
    ["{0}: the disk {1} is failing. Make sure that you have a copy of its files.", "{0}：磁盘 {1} 即将损坏。请确保你有其中文件的副本。", "{0}: el disco {1} está fallando. Asegúrese de tener una copia de sus archivos.", "{0}: Der Datenträger {1} droht auszufallen. Sorgen Sie dafür, dass Sie eine Kopie seiner Dateien haben.", "{0} : le disque {1} tombe en panne. Assurez-vous d'avoir une copie de ses fichiers.", "{0}: ディスク {1} が故障しかけています。中のファイルのコピーがあることを確認してください。"],
    [
        "{0}: the container {1} keeps restarting.",
        "{0}：容器 {1} 不断重启。",
        "{0}: el contenedor {1} se reinicia una y otra vez.",
        "{0}: Der Container {1} startet immer wieder neu.",
        "{0} : le conteneur {1} redémarre sans cesse.",
        "{0}: コンテナー {1} が再起動を繰り返しています。",
    ],
    [
        "{0}: the container {1} says it is not healthy.",
        "{0}：容器 {1} 报告自身状态不正常。",
        "{0}: el contenedor {1} indica que no está bien.",
        "{0}: Der Container {1} meldet, dass er nicht in Ordnung ist.",
        "{0} : le conteneur {1} indique qu'il n'est pas en bonne santé.",
        "{0}: コンテナー {1} が異常を報告しています。",
    ],
    [
        "{0}: the container {1} stopped with an error.",
        "{0}：容器 {1} 因错误而停止。",
        "{0}: el contenedor {1} se detuvo con un error.",
        "{0}: Der Container {1} wurde mit einem Fehler beendet.",
        "{0} : le conteneur {1} s'est arrêté sur une erreur.",
        "{0}: コンテナー {1} がエラーで停止しました。",
    ],
    ["Running for {0} d {1} h", "已运行 {0} 天 {1} 小时", "Encendido hace {0} d {1} h", "Läuft seit {0} T. {1} Std.", "En marche depuis {0} j {1} h", "起動から {0} 日 {1} 時間"],
    ["Running for {0} h {1} min", "已运行 {0} 小时 {1} 分钟", "Encendido hace {0} h {1} min", "Läuft seit {0} Std. {1} Min.", "En marche depuis {0} h {1} min", "起動から {0} 時間 {1} 分"],
    ["Disk: read {0}, write {1}", "磁盘：读取 {0}，写入 {1}", "Disco: lee {0}, escribe {1}", "Platte: liest {0}, schreibt {1}", "Disque : lit {0}, écrit {1}", "ディスク: 読取 {0}、書込 {1}"],
    [
        "Phone",
        "手机",
        "Teléfono",
        "Handy",
        "Téléphone",
        "スマホ",
    ],
    [
        "Alerts on your phone",
        "手机提醒",
        "Alertas en el teléfono",
        "Hinweise auf dem Handy",
        "Alertes sur votre téléphone",
        "スマホへの通知",
    ],
    [
        "Your phone can get an alert when something needs attention. This uses ntfy, a free app. Type the address of an ntfy server and a channel name of your own that is hard to guess, such as http://100.64.0.5:8090/hud-x7k2m9. Follow the same channel in the app. Leave the box empty to send nothing.",
        "有情况需要注意时，你的手机可以收到提醒。此功能使用免费应用 ntfy。请输入 ntfy 服务器的地址和一个自己取的、不易猜到的频道名，例如 http://100.64.0.5:8090/hud-x7k2m9。然后在应用中关注同一频道。留空则不发送任何内容。",
        "Su teléfono puede recibir una alerta cuando algo requiere atención. Para ello se usa ntfy, una aplicación gratuita. Escriba la dirección de un servidor ntfy y un nombre de canal propio que sea difícil de adivinar, como http://100.64.0.5:8090/hud-x7k2m9. Siga el mismo canal en la aplicación. Deje el cuadro vacío para no enviar nada.",
        "Ihr Handy kann einen Hinweis bekommen, wenn etwas Aufmerksamkeit braucht. Dafür gibt es die kostenlose App ntfy. Geben Sie die Adresse eines ntfy-Servers und einen eigenen, schwer zu erratenden Kanalnamen ein, z. B. http://100.64.0.5:8090/hud-x7k2m9. Folgen Sie demselben Kanal in der App. Lassen Sie das Feld leer, um nichts zu senden.",
        "Votre téléphone peut recevoir une alerte quand quelque chose est à vérifier. Cela passe par ntfy, une application gratuite. Saisissez l'adresse d'un serveur ntfy et un nom de canal à vous, difficile à deviner, comme http://100.64.0.5:8090/hud-x7k2m9. Suivez le même canal dans l'application. Laissez la case vide pour ne rien envoyer.",
        "確認が必要なことがあると、スマホで通知を受け取れます。これには無料アプリの ntfy を使います。ntfy サーバーのアドレスと、推測されにくい自分用のチャンネル名を入力してください (例: http://100.64.0.5:8090/hud-x7k2m9)。アプリでも同じチャンネルを購読してください。何も送らない場合は、空のままにします。",
    ],
    [
        "Only if your server asks for one.",
        "仅当服务器要求时才需要。",
        "Solo si su servidor lo pide.",
        "Nur wenn Ihr Server eines verlangt.",
        "Seulement si votre serveur en demande un.",
        "サーバーが求める場合だけ入力します。",
    ],
    [
        "Also send what the other computers in the list report",
        "同时发送列表中其他电脑报告的情况",
        "Enviar también lo que informan los otros equipos de la lista",
        "Auch senden, was die anderen Computer in der Liste melden",
        "Envoyer aussi ce que signalent les autres ordinateurs de la liste",
        "一覧にあるほかのコンピューターからの報告も送る",
    ],
    [
        "Without this, you get alerts about this computer, and about any other that stops answering. A Linux computer can send its own alerts.",
        "不勾选时，你会收到关于这台电脑的提醒，以及其他电脑停止响应的提醒。Linux 电脑可以自己发送提醒。",
        "Sin esto, recibe alertas sobre este equipo y sobre cualquier otro que deje de responder. Un equipo Linux puede enviar sus propias alertas.",
        "Ohne dies bekommen Sie Hinweise zu diesem Computer und zu jedem anderen, der nicht mehr antwortet. Ein Linux-Computer kann eigene Hinweise senden.",
        "Sinon, les alertes concernent cet ordinateur et tout autre qui ne répond plus. Un ordinateur Linux peut envoyer ses propres alertes.",
        "これを使わない場合に届くのは、このコンピューターの通知と、ほかのコンピューターが応答しなくなったときの通知です。Linux のコンピューターは、自分で通知を送れます。",
    ],
    [
        "Address",
        "地址",
        "Dirección",
        "Adresse",
        "Adresse",
        "アドレス",
    ],
    [
        "Access token",
        "访问令牌",
        "Token",
        "Zugriffstoken",
        "Jeton d'accès",
        "アクセス トークン",
    ],
    [
        "Send a test",
        "发送测试",
        "Enviar prueba",
        "Test senden",
        "Envoyer un test",
        "テストを送信",
    ],
    [
        "Sending...",
        "正在发送...",
        "Enviando...",
        "Wird gesendet...",
        "Envoi...",
        "送信中...",
    ],
    [
        "Sent. It should be on your phone now.",
        "已发送。你的手机现在应该已经收到。",
        "Enviado. Ya debería estar en su teléfono.",
        "Gesendet. Der Hinweis sollte jetzt auf Ihrem Handy sein.",
        "Envoyé. Le test devrait être sur votre téléphone maintenant.",
        "送信しました。スマホに届いているはずです。",
    ],
    [
        "Not sent: {0}.",
        "未发送：{0}。",
        "No se envió: {0}.",
        "Nicht gesendet: {0}.",
        "Non envoyé : {0}.",
        "送信できませんでした: {0}。",
    ],
    [
        "{0}: this is a test. Alerts from this computer will look like this.",
        "{0}：这是一条测试。这台电脑的提醒会是这个样子。",
        "{0}: esto es una prueba. Las alertas de este equipo serán así.",
        "{0}: Das ist ein Test. So sehen Hinweise von diesem Computer aus.",
        "{0} : ceci est un test. Les alertes de cet ordinateur ressembleront à ceci.",
        "{0}: これはテストです。このコンピューターからの通知はこのように表示されます。",
    ],
    [
        "the server refused it ({0}); it may need an access token",
        "服务器拒绝了这条提醒（{0}），可能需要访问令牌",
        "el servidor lo rechazó ({0}); puede que necesite un token de acceso",
        "der Server hat es abgelehnt ({0}); vielleicht braucht er ein Zugriffstoken",
        "le serveur l'a refusé ({0}) ; il faut peut-être un jeton d'accès",
        "サーバーに拒否されました ({0})。アクセス トークンが必要かもしれません",
    ],
    [
        "the server did not accept it (code {0})",
        "服务器没有接受这条提醒（代码 {0}）",
        "el servidor no lo aceptó (código {0})",
        "der Server hat es nicht angenommen (Code {0})",
        "le serveur ne l'a pas accepté (code {0})",
        "サーバーが受け付けませんでした (コード {0})",
    ],
    [
        "no server with that name was found",
        "找不到使用该名称的服务器",
        "no se encontró ningún servidor con ese nombre",
        "es wurde kein Server mit diesem Namen gefunden",
        "aucun serveur de ce nom n'a été trouvé",
        "その名前のサーバーが見つかりませんでした",
    ],
    [
        "what answered at that address is not a web server",
        "在该地址响应的不是网页服务器",
        "lo que respondió en esa dirección no es un servidor web",
        "unter dieser Adresse antwortet kein Webserver",
        "ce qui a répondu à cette adresse n'est pas un serveur web",
        "そのアドレスで応答したのは Web サーバーではありません",
    ],
    [
        "the server did not answer, or Windows does not trust its certificate",
        "服务器没有响应，或者 Windows 不信任它的证书",
        "el servidor no respondió, o Windows no confía en su certificado",
        "der Server hat nicht geantwortet, oder Windows vertraut seinem Zertifikat nicht",
        "le serveur n'a pas répondu, ou Windows ne fait pas confiance à son certificat",
        "サーバーが応答しないか、Windows がサーバーの証明書を信頼していません",
    ],
    [
        "Please type the address of an ntfy server with a channel, such as http://100.64.0.5:8090/hud-x7k2m9, or leave it empty.",
        "请输入带频道的 ntfy 服务器地址，例如 http://100.64.0.5:8090/hud-x7k2m9，或留空。",
        "Escriba la dirección de un servidor ntfy con un canal, como http://100.64.0.5:8090/hud-x7k2m9, o déjela vacía.",
        "Bitte geben Sie die Adresse eines ntfy-Servers mit Kanal ein, zum Beispiel http://100.64.0.5:8090/hud-x7k2m9, oder lassen Sie das Feld leer.",
        "Veuillez saisir l'adresse d'un serveur ntfy avec un canal, comme http://100.64.0.5:8090/hud-x7k2m9, ou laisser la case vide.",
        "ntfy サーバーのアドレスをチャンネル付きで入力するか (例: http://100.64.0.5:8090/hud-x7k2m9)、空のままにしてください。",
    ],
    [
        "An access token can contain only letters, digits, dots, hyphens and underscores. Please check what you typed.",
        "访问令牌只能包含字母、数字、点、连字符和下划线。请检查你输入的内容。",
        "Un token de acceso solo puede contener letras, números, puntos, guiones y guiones bajos. Revise lo que escribió.",
        "Ein Zugriffstoken kann nur Buchstaben, Ziffern, Punkte, Bindestriche und Unterstriche enthalten. Bitte prüfen Sie Ihre Eingabe.",
        "Un jeton d'accès ne peut contenir que des lettres, des chiffres, des points, des traits d'union et des traits de soulignement. Veuillez vérifier ce que vous avez saisi.",
        "アクセス トークンに使えるのは、英字、数字、ピリオド、ハイフン、アンダースコアだけです。入力した内容を確認してください。",
    ],
    [
        "The folder {0} already holds days of a log. They are from another computer with the same name, or from this one before Windows was installed again. Do you want to use this folder?\n\nYes: this computer takes over the folder, shows those days and adds its own.\n\nNo: nothing in the folder is changed. This computer keeps its days in another folder beside it.",
        "文件夹 {0} 中已有一些日期的日志。它们来自另一台同名的电脑，或来自重新安装 Windows 之前的这台电脑。要使用此文件夹吗？\n\n是：这台电脑接管此文件夹，显示其中的日志，并加入自己的日志。\n\n否：不更改此文件夹中的任何内容。这台电脑把自己的日志保存在旁边的另一个文件夹中。",
        "La carpeta {0} ya contiene días de un registro. Son de otro equipo con el mismo nombre, o de este antes de que se volviera a instalar Windows. ¿Desea usar esta carpeta?\n\nSí: este equipo se queda con la carpeta, muestra esos días y añade los suyos.\n\nNo: no se cambia nada en la carpeta. Este equipo guarda sus días en otra carpeta que está al lado.",
        "Der Ordner {0} enthält schon Tage eines Protokolls. Sie stammen von einem anderen Computer mit demselben Namen oder von diesem, bevor Windows neu installiert wurde. Möchten Sie diesen Ordner verwenden?\n\nJa: Dieser Computer übernimmt den Ordner, zeigt diese Tage und fügt seine eigenen hinzu.\n\nNein: In dem Ordner wird nichts geändert. Dieser Computer bewahrt seine Tage in einem anderen Ordner daneben auf.",
        "Le dossier {0} contient déjà des jours d'un journal. Ils viennent d'un autre ordinateur du même nom, ou de celui-ci avant une réinstallation de Windows. Voulez-vous utiliser ce dossier ?\n\nOui : cet ordinateur reprend le dossier, affiche ces jours et y ajoute les siens.\n\nNon : rien n'est modifié dans le dossier. Cet ordinateur garde ses jours dans un autre dossier, à côté.",
        "フォルダー {0} には、すでにログが入っています。同じ名前の別のコンピューターのログか、Windows を再インストールする前のこのコンピューターのログです。このフォルダーを使いますか?\n\nはい: このコンピューターがフォルダーを引き継ぎ、中のログを表示して、自分のログを追加します。\n\nいいえ: フォルダーの中は何も変更しません。このコンピューターのログは、同じ場所にある別のフォルダーに保存します。",
    ],
    [
        "This folder already holds days of a log. They are from another computer, or from this one before Windows was installed again. Do you want to use this folder?\n\nYes: this computer takes over the folder and adds its days to them.\n\nNo: nothing is changed, and you can choose another folder.",
        "此文件夹中已有一些日期的日志。它们来自另一台电脑，或来自重新安装 Windows 之前的这台电脑。要使用此文件夹吗？\n\n是：这台电脑接管此文件夹，并把自己的日志加入其中。\n\n否：不做任何更改，你可以选择其他文件夹。",
        "Esta carpeta ya contiene días de un registro. Son de otro equipo, o de este antes de que se volviera a instalar Windows. ¿Desea usar esta carpeta?\n\nSí: este equipo se queda con la carpeta y añade sus días a los que ya hay.\n\nNo: no se cambia nada y puede elegir otra carpeta.",
        "Dieser Ordner enthält schon Tage eines Protokolls. Sie stammen von einem anderen Computer oder von diesem, bevor Windows neu installiert wurde. Möchten Sie diesen Ordner verwenden?\n\nJa: Dieser Computer übernimmt den Ordner und fügt seine Tage hinzu.\n\nNein: Es wird nichts geändert, und Sie können einen anderen Ordner wählen.",
        "Ce dossier contient déjà des jours d'un journal. Ils viennent d'un autre ordinateur, ou de celui-ci avant une réinstallation de Windows. Voulez-vous utiliser ce dossier ?\n\nOui : cet ordinateur reprend le dossier et y ajoute ses jours.\n\nNon : rien n'est modifié, et vous pouvez choisir un autre dossier.",
        "このフォルダーには、すでにログが入っています。別のコンピューターのログか、Windows を再インストールする前のこのコンピューターのログです。このフォルダーを使いますか?\n\nはい: このコンピューターがフォルダーを引き継ぎ、自分のログを追加します。\n\nいいえ: 何も変更しません。別のフォルダーを選べます。",
    ],
    [
        "Some days of the log could not be read just now, so they are left out here. Their folder may be out of reach or in use by another program. Please try again later.",
        "日志中有些日期现在无法读取，因此未包含在这里。它们所在的文件夹可能无法访问，或正被其他程序使用。请稍后重试。",
        "Algunos días del registro no se pudieron leer en este momento, así que aquí no se incluyen. Puede que no se pueda acceder a su carpeta o que otro programa la esté usando. Inténtelo de nuevo más tarde.",
        "Einige Tage des Protokolls konnten gerade nicht gelesen werden und fehlen deshalb hier. Ihr Ordner ist vielleicht nicht erreichbar oder wird von einem anderen Programm verwendet. Bitte versuchen Sie es später erneut.",
        "Certains jours du journal n'ont pas pu être lus à l'instant. Ils ne sont donc pas affichés ici. Leur dossier est peut-être inaccessible, ou utilisé par un autre programme. Veuillez réessayer plus tard.",
        "一部の日のログを今は読み取れないため、ここには含まれていません。フォルダーにアクセスできないか、別のプログラムが使用中の可能性があります。後でもう一度お試しください。",
    ],
    [
        "The file is saved, but some days of the log are not in it, because they could not be read just now. Their folder may be out of reach or in use by another program. To include them, save the file again later.",
        "文件已保存，但不包含日志中的某些日期，因为它们现在无法读取。它们所在的文件夹可能无法访问，或正被其他程序使用。要包含它们，请稍后再次保存该文件。",
        "El archivo está guardado, pero le faltan algunos días del registro, porque no se pudieron leer en este momento. Puede que no se pueda acceder a su carpeta o que otro programa la esté usando. Para incluirlos, vuelva a guardar el archivo más tarde.",
        "Die Datei ist gespeichert, aber einige Tage des Protokolls fehlen darin, weil sie gerade nicht gelesen werden konnten. Ihr Ordner ist vielleicht nicht erreichbar oder wird von einem anderen Programm verwendet. Speichern Sie die Datei später erneut, damit sie auch diese Tage enthält.",
        "Le fichier est enregistré, mais il y manque certains jours du journal, car ils n'ont pas pu être lus à l'instant. Leur dossier est peut-être inaccessible, ou utilisé par un autre programme. Pour les inclure, enregistrez de nouveau le fichier plus tard.",
        "ファイルは保存しましたが、一部の日のログは今読み取れなかったため、入っていません。フォルダーにアクセスできないか、別のプログラムが使用中の可能性があります。その分も含めるには、後でもう一度ファイルを保存してください。",
    ],
    [
        "You chose this folder yourself. If you install the meters again later, choose it again in Settings.",
        "此文件夹是你自己选择的。以后如果重新安装仪表，请在“设置”中再次选择它。",
        "Usted mismo eligió esta carpeta. Si más adelante vuelve a instalar los medidores, elíjala de nuevo en Configuración.",
        "Diesen Ordner haben Sie selbst gewählt. Wenn Sie die Anzeigen später wieder installieren, wählen Sie ihn in den Einstellungen erneut.",
        "Vous avez choisi ce dossier vous-même. Si vous réinstallez les compteurs plus tard, choisissez-le de nouveau dans Paramètres.",
        "このフォルダーはご自身で選んだものです。後でメーターをもう一度インストールしたときは、[設定] でこのフォルダーを選び直してください。",
    ],
    [
        "Some days of the log could not be moved to that folder, so they are not with the others. They are still in {0}.",
        "有些日期的日志无法移动到该文件夹，因此没有和其他日志放在一起。它们仍在 {0}。",
        "Algunos días del registro no se pudieron mover a esa carpeta, así que no están con los demás. Siguen en {0}.",
        "Einige Tage des Protokolls konnten nicht in diesen Ordner verschoben werden und sind deshalb nicht bei den anderen. Sie sind noch in {0}.",
        "Certains jours du journal n'ont pas pu être déplacés vers ce dossier. Ils ne sont donc pas avec les autres. Ils sont encore dans {0}.",
        "一部の日のログは、そのフォルダーに移動できなかったため、ほかの日と別の場所にあります。今も {0} に残っています。",
    ],
    ["Battery {0}%", "电池 {0}%", "Batería {0}%", "Akku {0} %", "Batterie {0} %", "バッテリー {0}%"],
    ["Dismiss", "忽略", "Descartar", "Ausblenden", "Ignorer", "非表示"],
    ["and {0} more", "另有 {0} 项", "y {0} más", "und {0} weitere", "et {0} de plus", "ほか {0} 件"],
    ["No answer for {0}", "已有 {0}无响应", "Sin respuesta: {0}", "Keine Antwort: {0}", "Sans réponse : {0}", "応答なし: {0}"],
    ["Disk {0} is failing", "磁盘 {0} 即将损坏", "Disco {0}: está fallando", "Datenträger {0} droht auszufallen", "Le disque {0} tombe en panne", "ディスク {0} が故障寸前"],
    ["Disk {0} has a problem", "磁盘 {0} 有问题", "Disco {0}: tiene un problema", "Datenträger {0} hat ein Problem", "Le disque {0} a un problème", "ディスク {0} に問題あり"],
    ["RAID {0} is not running", "RAID {0} 未运行", "RAID {0}: no funciona", "RAID {0} läuft nicht", "RAID {0} : ne fonctionne pas", "RAID {0} が停止中"],
    ["RAID {0} is missing a disk", "RAID {0} 缺少一块磁盘", "RAID {0}: le falta un disco", "RAID {0}: ein Datenträger fehlt", "RAID {0} : il manque un disque", "RAID {0} のディスクが不足"],
    ["{0} keeps restarting", "{0} 不断重启", "{0}: se reinicia sin parar", "{0} startet immer wieder neu", "{0} redémarre sans cesse", "{0} が再起動を繰り返し中"],
    ["{0} is not healthy", "{0} 状态不正常", "{0}: no está bien", "{0} ist nicht in Ordnung", "{0} n'est pas en bonne santé", "{0} が正常でない"],
    ["{0} stopped with an error", "{0} 因错误停止", "{0}: se detuvo con un error", "{0}: mit einem Fehler beendet", "{0} : arrêt sur une erreur", "{0} がエラーで停止"],
    ["{0} too hot: {1}", "{0} 过热：{1}", "{0} demasiado caliente: {1}", "{0} zu heiß: {1}", "{0} trop chaud : {1}", "{0} が高温: {1}"],
    ["Battery worn ({0}%)", "电池老化（{0}%）", "Batería desgastada ({0}%)", "Akku verschlissen ({0} %)", "Batterie usée ({0} %)", "バッテリー劣化 ({0}%)"],
    [
        "UPS {0}%, on mains power",
        "UPS {0}%，市电正常",
        "UPS {0}%, con corriente",
        "USV {0} %, am Stromnetz",
        "Onduleur {0} %, sur secteur",
        "UPS {0}%、電源接続",
    ],
    [
        "UPS {0}%, power out",
        "UPS {0}%，已停电",
        "UPS {0}%, sin corriente",
        "USV {0} %, Stromausfall",
        "Onduleur {0} %, coupure de courant",
        "UPS {0}%、停電中",
    ],
    [
        "{0}: the power is out. Its UPS is at {1}%.",
        "{0}：停电了。UPS 电量为 {1}%。",
        "{0}: no hay corriente. Su UPS está al {1}%.",
        "{0}: Der Strom ist ausgefallen. Die USV steht bei {1} %.",
        "{0} : coupure de courant. Son onduleur est à {1} %.",
        "{0}: 停電しています。UPS は {1}% です。",
    ],
    [
        "{0}: the power is out and its UPS is down to {1}%.",
        "{0}：停电中，UPS 电量已降至 {1}%。",
        "{0}: no hay corriente y su UPS ha bajado al {1}%.",
        "{0}: Der Strom ist ausgefallen, und die USV ist auf {1} % gesunken.",
        "{0} : coupure de courant, et son onduleur est descendu à {1} %.",
        "{0}: 停電が続き、UPS が {1}% まで減りました。",
    ],
    ["Battery {0}%, plugged in", "电池 {0}%，已接通电源", "Batería {0}%, enchufado", "Akku {0} %, am Stromnetz", "Batterie {0} %, sur secteur", "バッテリー {0}%、電源接続"],
    [
        "{0} is unplugged. Its battery is at {1}%.",
        "{0} 已断开电源。电池电量为 {1}%。",
        "{0} está desenchufado. Su batería está al {1}%.",
        "{0} ist nicht am Stromnetz. Der Akku steht bei {1} %.",
        "{0} est débranché. Sa batterie est à {1} %.",
        "{0} の電源が外れました。バッテリーは {1}% です。",
    ],
    [
        "{0}: the battery is at {1}% and not charging.",
        "{0}：电池电量为 {1}%，未在充电。",
        "{0}: la batería está al {1}% y no se está cargando.",
        "{0}: Der Akku steht bei {1} % und lädt nicht.",
        "{0} : la batterie est à {1} % et ne se charge pas.",
        "{0}: バッテリーは {1}% で、充電されていません。",
    ],
    [
        "{0}: the battery is worn. It holds {1}% of the charge it held when new.",
        "{0}：电池已老化。充满后的电量为全新时的 {1}%。",
        "{0}: la batería está desgastada. Guarda el {1}% de la carga que guardaba cuando era nueva.",
        "{0}: Der Akku ist verschlissen. Er fasst noch {1} % der Ladung, die er neu fasste.",
        "{0} : la batterie est usée. Elle stocke {1} % de la charge qu'elle stockait à l'état neuf.",
        "{0}: バッテリーが劣化しています。容量は新品時の {1}% です。",
    ],
    ["Updates waiting: {0}", "待安装的更新：{0}", "Por actualizar: {0}", "Updates stehen aus: {0}", "Mises à jour : {0}", "インストール待ちの更新: {0}"],
    ["Restart needed", "需要重启", "Hay que reiniciar", "Neustart nötig", "Redémarrage requis", "再起動が必要"],
    ["Containers stopped: {0}", "已停止的容器：{0}", "Contenedores detenidos: {0}", "Gestoppte Container: {0}", "Conteneurs arrêtés : {0}", "停止中のコンテナー: {0}"],
    ["Watch", "监视", "Vigilar", "Prüfen", "Surveiller", "監視"],
    ["Watch more", "监视更多", "Vigilar más cosas", "Mehr prüfen", "Surveiller davantage", "監視の追加"],
    [
        "Nothing here is checked until you choose it. This computer does the checks, and the computers that list it see the results too. If 1.1.1.1 does not answer, it also asks 9.9.9.9. If you type another address, it asks only that one.",
        "这里的项目在你选择之后才会检查。检查由这台电脑进行，列表中有这台电脑的其他电脑也能看到结果。如果 1.1.1.1 没有响应，还会询问 9.9.9.9。如果你输入其他地址，则只询问该地址。",
        "Aquí no se comprueba nada hasta que usted lo elija. Este equipo hace las comprobaciones, y los equipos que lo tienen en su lista también ven los resultados. Si 1.1.1.1 no responde, pregunta también a 9.9.9.9. Si escribe otra dirección, pregunta solo a esa.",
        "Hier wird nichts geprüft, bis Sie es auswählen. Dieser Computer prüft selbst. Computer, die ihn in ihrer Liste haben, sehen die Ergebnisse auch. Antwortet 1.1.1.1 nicht, fragt er auch 9.9.9.9. Geben Sie eine andere Adresse ein, fragt er nur diese.",
        "Rien n'est vérifié ici sans votre choix. Cet ordinateur fait les vérifications, et ceux qui l'ont dans leur liste voient aussi les résultats. Si 1.1.1.1 ne répond pas, il interroge aussi 9.9.9.9. Si vous saisissez une autre adresse, il n'interroge que celle-là.",
        "ここで選ぶまで、何も確認されません。確認するのはこのコンピューターで、これを一覧に入れているコンピューターにも結果が表示されます。1.1.1.1 が応答しないときは 9.9.9.9 にも確認します。別のアドレスを入力すると、そこだけに確認します。",
    ],
    ["Services and programs", "服务和程序", "Servicios y programas", "Dienste und Programme", "Services et programmes", "サービスとプログラム"],
    [
        "Type up to 8, with commas between them, such as Spooler, backup.exe. You get a notice when one is not running.",
        "最多输入 8 个，用逗号分隔，例如 Spooler, backup.exe。其中一个未运行时，你会收到通知。",
        "Escriba hasta 8, separados por comas, como Spooler, backup.exe. Recibe una notificación cuando uno no está en ejecución.",
        "Geben Sie bis zu 8 ein, mit Kommas getrennt, z. B. Spooler, backup.exe. Sie bekommen eine Benachrichtigung, wenn eines davon nicht läuft.",
        "Saisissez-en jusqu'à 8, séparés par des virgules, comme Spooler, backup.exe. Vous recevez une notification quand l'un d'eux n'est pas en marche.",
        "8 個まで、コンマで区切って入力します (例: Spooler, backup.exe)。動いていないものがあると通知します。",
    ],
    ["Antivirus, firewall and BitLocker", "防病毒软件、防火墙和 BitLocker", "Antivirus, firewall y BitLocker", "Virenschutz, Firewall und BitLocker", "Antivirus, pare-feu et BitLocker", "ウイルス対策、ファイアウォール、BitLocker"],
    [
        "The program checks these and never changes them. You get a notice when the antivirus or the firewall is off.",
        "程序只检查这些项目，绝不更改它们。防病毒软件或防火墙关闭时，你会收到通知。",
        "El programa los comprueba y nunca los cambia. Le notifica si el antivirus o el firewall está desactivado.",
        "Das Programm prüft nur und ändert nichts. Benachrichtigung, wenn Virenschutz oder Firewall aus ist.",
        "Le programme les vérifie sans jamais les modifier. Une notification signale un antivirus ou un pare-feu désactivé.",
        "このプログラムは確認するだけで、変更はしません。ウイルス対策かファイアウォールがオフのときに通知します。",
    ],
    ["The router", "路由器", "El router", "Der Router", "Le routeur", "ルーター"],
    ["The internet, by asking this", "互联网，询问此地址", "Internet, preguntando a", "Das Internet, über Adresse", "Internet, en interrogeant", "インターネット (確認先)"],
    ["Devices", "设备", "Dispositivos", "Geräte", "Appareils", "機器"],
    [
        "Type up to 8, with commas between them, such as Printer=192.168.1.50. If one does not answer a ping, add a port, such as nas.local:445. You get a notice when one does not answer.",
        "最多输入 8 个，用逗号分隔，例如 Printer=192.168.1.50。如果某个设备不响应 ping，请加上端口，例如 nas.local:445。其中一个没有响应时，你会收到通知。",
        "Escriba hasta 8, separados por comas, como Printer=192.168.1.50. Si uno no responde a un ping, añada un puerto, como nas.local:445. Recibe una notificación cuando uno no responde.",
        "Geben Sie bis zu 8 ein, mit Kommas getrennt, z. B. Printer=192.168.1.50. Wenn ein Gerät nicht auf Ping antwortet, geben Sie auch einen Port an, z. B. nas.local:445. Sie bekommen eine Benachrichtigung, wenn eines nicht antwortet.",
        "Saisissez-en jusqu'à 8, séparés par des virgules, comme Imprimante=192.168.1.50. Si un appareil ne répond pas au ping, ajoutez un port, comme nas.local:445. Vous recevez une notification quand l'un d'eux ne répond pas.",
        "8 個まで、コンマで区切って入力します (例: Printer=192.168.1.50)。ping に応答しない機器には、ポートを付けます (例: nas.local:445)。応答しない機器があると通知します。",
    ],
    ["Check now", "立即检查", "Comprobar ahora", "Jetzt prüfen", "Vérifier maintenant", "今すぐ確認"],
    ["Checking...", "正在检查...", "Comprobando...", "Wird geprüft...", "Vérification...", "確認しています..."],
    ["There is nothing to check yet. Please choose something to watch first.", "还没有要检查的内容。请先选择要监视的内容。", "Aún no hay nada que comprobar. Primero elija algo que vigilar.", "Es gibt noch nichts zu prüfen. Bitte wählen Sie zuerst etwas aus.", "Il n'y a encore rien à vérifier. Veuillez d'abord choisir quelque chose à surveiller.", "確認するものがまだありません。先に監視するものを選んでください。"],
    [
        "Please type {0} as a name or an address, such as Printer=192.168.1.50, with a port after a colon if it needs one.",
        "请将 {0} 写成名称或地址，例如 Printer=192.168.1.50；如果需要端口，请写在冒号后面。",
        "Escriba {0} como nombre o dirección, por ejemplo Printer=192.168.1.50, con un puerto tras dos puntos si lo necesita.",
        "Bitte geben Sie {0} als Namen oder Adresse ein, zum Beispiel Printer=192.168.1.50, bei Bedarf mit einem Port nach einem Doppelpunkt.",
        "Veuillez saisir {0} sous forme de nom ou d'adresse, comme Imprimante=192.168.1.50, avec un port après deux-points s'il en faut un.",
        "{0} は名前かアドレスで入力してください (例: Printer=192.168.1.50)。必要ならコロンの後にポートを付けます。",
    ],
    [
        "At most 8 can be watched, so this would be left out: {0}. Please remove the ones you need least.",
        "最多监视 8 个，因此以下内容不会被监视：{0}。请删去你最不需要的。",
        "Se pueden vigilar 8 como máximo, así que esto quedaría fuera: {0}. Quite los que menos necesite.",
        "Es können höchstens 8 geprüft werden, daher würde dies wegfallen: {0}. Bitte entfernen Sie, was Sie am wenigsten brauchen.",
        "8 éléments au plus peuvent être surveillés. Ceci serait donc laissé de côté : {0}. Veuillez retirer ceux dont vous avez le moins besoin.",
        "監視できるのは 8 個までなので、これは対象外になります: {0}。最も必要のないものから取り除いてください。",
    ],
    [
        "Two devices are called {0}, and only the first would be watched. Please give each a name of its own, such as Printer 2=192.168.1.51.",
        "有两个设备都叫 {0}，只有第一个会被监视。请为每个设备取不同的名称，例如 Printer 2=192.168.1.51。",
        "Dos dispositivos se llaman {0} y solo se vigilaría el primero. Dé a cada uno un nombre propio, como Printer 2=192.168.1.51.",
        "Zwei Geräte heißen {0}, und nur das erste würde geprüft. Bitte geben Sie jedem einen eigenen Namen, zum Beispiel Printer 2=192.168.1.51.",
        "Deux appareils s'appellent {0}, et seul le premier serait surveillé. Veuillez donner à chacun son propre nom, comme Imprimante 2=192.168.1.51.",
        "{0} という名前の機器が 2 つあり、監視されるのは最初の 1 つだけです。それぞれに別の名前を付けてください (例: Printer 2=192.168.1.51)。",
    ],
    ["Router", "路由器", "Router", "Router", "Routeur", "ルーター"],
    ["Internet", "互联网", "Internet", "Internet", "Internet", "インターネット"],
    ["{0}: no answer", "{0}：没有响应", "{0}: sin respuesta", "{0}: keine Antwort", "{0} : pas de réponse", "{0}: 応答なし"],
    ["{0}: not known", "{0}：未知", "{0}: no se sabe", "{0}: nicht bekannt", "{0} : inconnu", "{0}: 不明"],
    ["{0}: works", "{0}：正常", "{0}: funciona", "{0}: in Ordnung", "{0} : fonctionne", "{0}: 正常"],
    ["{0} {1} ms", "{0} {1} 毫秒", "{0} {1} ms", "{0} {1} ms", "{0} {1} ms", "{0} {1} ms"],
    ["{0} {1} ms ({2}% lost)", "{0} {1} 毫秒（丢失 {2}%）", "{0} {1} ms (pierde {2}%)", "{0} {1} ms, Verlust {2} %", "{0} {1} ms, perte {2} %", "{0} {1} ms 損失{2}%"],
    ["{0}: not running", "{0}：未运行", "{0}: no está en ejecución", "{0}: läuft nicht", "{0} : pas en marche", "{0}: 停止中"],
    ["Running: {0}", "正在运行：{0}", "En ejecución: {0}", "Läuft: {0}", "En marche : {0}", "動作中: {0}"],
    ["Antivirus", "防病毒软件", "Antivirus", "Virenschutz", "Antivirus", "ウイルス対策"],
    ["Firewall", "防火墙", "Firewall", "Firewall", "Pare-feu", "ファイアウォール"],
    ["{0} on", "{0}已开启", "{0} activado", "{0} an", "{0} activé", "{0} オン"],
    ["{0} off", "{0}已关闭", "{0} desactivado", "{0} aus", "{0} désactivé", "{0} オフ"],
    ["{0} needs attention", "{0}需要注意", "{0} requiere atención", "{0} braucht Aufmerksamkeit", "{0} : à vérifier", "{0}: 要確認"],
    ["{0} paused or not finished", "{0} 已暂停或未完成", "{0} en pausa o sin terminar", "{0} angehalten oder nicht fertig", "{0} suspendu ou inachevé", "{0} 一時停止中または未完了"],
    ["{0}: {1} is not running.", "{0}：{1} 未运行。", "{0}: {1} no está en ejecución.", "{0}: {1} läuft nicht.", "{0} : {1} n'est pas en marche.", "{0}: {1} が動作していません。"],
    [
        "{0}: the router has not answered for {1}.",
        "{0}：路由器已有 {1}没有响应。",
        "{0}: el router no responde desde hace {1}.",
        "{0}: Der Router antwortet seit {1} nicht.",
        "{0} : le routeur ne répond plus depuis {1}.",
        "{0}: ルーターが {1}応答していません。",
    ],
    [
        "{0}: the internet has not answered for {1}.",
        "{0}：互联网已有 {1}没有响应。",
        "{0}: internet no responde desde hace {1}.",
        "{0}: Das Internet antwortet seit {1} nicht.",
        "{0} : Internet ne répond plus depuis {1}.",
        "{0}: インターネットが {1}応答していません。",
    ],
    [
        "{0}: {1} has not answered for {2}.",
        "{0}：{1} 已有 {2}没有响应。",
        "{0}: {1} no responde desde hace {2}.",
        "{0}: {1} antwortet seit {2} nicht.",
        "{0} : {1} ne répond plus depuis {2}.",
        "{0}: {1} が {2}応答していません。",
    ],
    ["{0}: the antivirus is off.", "{0}：防病毒软件已关闭。", "{0}: el antivirus está desactivado.", "{0}: Der Virenschutz ist aus.", "{0} : l'antivirus est désactivé.", "{0}: ウイルス対策がオフです。"],
    ["{0}: the firewall is off.", "{0}：防火墙已关闭。", "{0}: el firewall está desactivado.", "{0}: Die Firewall ist aus.", "{0} : le pare-feu est désactivé.", "{0}: ファイアウォールがオフです。"],
    [
        "{0}: Windows says that the antivirus needs attention. Open Windows Security there to see why.",
        "{0}：Windows 提示防病毒软件需要注意。请在该电脑上打开“Windows 安全中心”查看原因。",
        "{0}: Windows indica que el antivirus requiere atención. Abra Seguridad de Windows en ese equipo para ver por qué.",
        "{0}: Windows meldet, dass der Virenschutz Aufmerksamkeit braucht. Öffnen Sie dort die Windows-Sicherheit, um den Grund zu sehen.",
        "{0} : Windows signale que l'antivirus est à vérifier. Ouvrez Sécurité Windows sur cet ordinateur pour savoir pourquoi.",
        "{0}: Windows によると、ウイルス対策の確認が必要です。理由を見るには、そのコンピューターで Windows セキュリティを開いてください。",
    ],
    ["Needs attention: {0}", "需要注意：{0}", "Requiere atención: {0}", "Braucht Aufmerksamkeit: {0}", "À vérifier : {0}", "要確認: {0}"],
    ["mini bars", "迷你条形图", "minibarras", "Minibalken", "mini-barres", "ミニバー"],
    ["&Let them wake this computer from sleep", "允许它们将这台电脑从睡眠中唤醒(&L)", "&Permitir que despierten este equipo de la suspensión", "Andere dür&fen den PC aus dem Energiesparmodus wecken", "&Les laisser réveiller cet ordinateur en veille", "ほかのコンピューターにこのコンピューターのスリープ解除を許可する(&L)"],
    ["Wake", "唤醒", "Despertar", "Wecken", "Réveiller", "スリープ解除"],
    ["Wake signal sent", "已发送唤醒信号", "Señal para despertar enviada", "Wecksignal gesendet", "Signal de réveil envoyé", "スリープ解除の信号を送信しました"],
    ["{0}: the disk {1} reports a problem or no longer answers.", "{0}：磁盘 {1} 报告了问题或不再响应。", "{0}: el disco {1} informa de un problema o ya no responde.", "{0}: Der Datenträger {1} meldet ein Problem oder antwortet nicht mehr.", "{0} : le disque {1} signale un problème ou ne répond plus.", "{0}: ディスク {1} が問題を報告しているか、応答していません。"],
    [
        "{0}: the {1} has been too hot for {2}. It is at {3} now.",
        "{0}：{1} 已持续过热 {2}，现在为 {3}。",
        "{0}: la {1} está demasiado caliente desde hace {2}. Ahora está a {3}.",
        "{0}: Die {1} ist seit {2} zu heiß. Ihre Temperatur liegt jetzt bei {3}.",
        "{0} : le {1} est trop chaud depuis {2}. Il est maintenant à {3}.",
        "{0}: {1} の高温が {2}続いています。現在は {3} です。",
    ],
    [
        "Show a &Windows notice when something needs attention",
        "有情况需要注意时显示 Windows 通知(&W)",
        "Noti&ficarme en Windows cuando algo requiera atención",
        "Benac&hrichtigung, wenn etwas Aufmerksamkeit braucht",
        "Notification &Windows si quelque chose est à vérifier",
        "確認が必要なときに Windows の通知を表示する(&W)",
    ],
    [
        "Choose which warnings you want and when each one starts.",
        "选择需要哪些警告，以及每种警告从何时开始。",
        "Elija qué advertencias quiere y cuándo empieza cada una.",
        "Wählen Sie, welche Warnungen Sie möchten und ab wann jede beginnt.",
        "Choisissez les avertissements que vous voulez et quand chacun commence.",
        "どの警告を受け取るか、それぞれいつ警告を始めるかを選べます。",
    ],
    [
        "Warnings",
        "警告",
        "Advertencias",
        "Warnungen",
        "Avertissements",
        "警告",
    ],
    [
        "If you turn a warning off, it gives no notice, no triangle, no red text and no alert on your phone. The number is where the warning starts.",
        "关闭某种警告后，它不会再有通知、三角标志和红字，也不会向你的手机发送提醒。数字表示达到什么程度开始警告。",
        "Si desactiva una advertencia, no da ninguna notificación, ni triángulo, ni texto en rojo, ni alerta en el teléfono. El número indica dónde empieza la advertencia.",
        "Wenn Sie eine Warnung ausschalten, gibt es dafür keine Benachrichtigung, kein Dreieck, keinen roten Text und keinen Hinweis auf dem Handy. Die Zahl ist der Wert, ab dem gewarnt wird.",
        "Si vous désactivez un avertissement, il ne donne ni notification, ni triangle, ni texte rouge, ni alerte sur votre téléphone. Le nombre est le seuil où l'avertissement commence.",
        "警告をオフにすると、その警告の通知、三角マーク、赤い文字、スマホへの通知がすべて出なくなります。数字は、警告が始まる値です。",
    ],
    [
        "If you leave the temperature empty, the chip's own limit counts.",
        "如果不填温度，则以芯片自身的上限为准。",
        "Si deja la temperatura vacía, cuenta el límite propio del chip.",
        "Wenn Sie die Temperatur leer lassen, gilt die eigene Grenze des Chips.",
        "Si vous laissez la température vide, c'est la limite propre à la puce qui compte.",
        "温度を空のままにすると、チップ自体の上限を使います。",
    ],
    [
        "The meters show no temperatures now, so there is no temperature warning. To show them, choose a unit under \"Temperature\" in the meters' menu.",
        "仪表现在不显示温度，因此没有温度警告。要显示温度，请在仪表菜单的“温度”中选择一个单位。",
        "Los medidores no muestran temperaturas ahora, así que no hay advertencia de temperatura. Para mostrarlas, elija una unidad en \"Temperatura\", en el menú de los medidores.",
        "Die Anzeigen zeigen jetzt keine Temperaturen, daher gibt es keine Temperaturwarnung. Um sie zu zeigen, wählen Sie im Menü der Anzeigen unter „Temperatur“ eine Einheit.",
        "Les compteurs n'affichent pas de température, donc il n'y a pas d'avertissement de température. Pour les afficher, choisissez une unité sous « Température » dans le menu des compteurs.",
        "今はメーターに温度が表示されていないため、温度の警告は出ません。表示するには、メーターのメニューの [温度] で単位を選んでください。",
    ],
    [
        "The CPU meter is not shown, so there is no temperature warning for this computer's processor.",
        "CPU 仪表未显示，因此没有这台电脑处理器的温度警告。",
        "El medidor de CPU no se muestra, así que no hay advertencia de temperatura para el procesador de este equipo.",
        "Die CPU-Anzeige wird nicht gezeigt, daher gibt es für den Prozessor dieses Computers keine Temperaturwarnung.",
        "Le compteur CPU n'est pas affiché. Il n'y a donc pas d'avertissement de température pour le processeur de cet ordinateur.",
        "CPU メーターが表示されていないため、このコンピューターのプロセッサの温度の警告は出ません。",
    ],
    [
        "The GPU meter is not shown, so there is no temperature warning for this computer's graphics chip.",
        "GPU 仪表未显示，因此没有这台电脑显卡的温度警告。",
        "El medidor de GPU no se muestra, así que no hay advertencia de temperatura para el chip gráfico de este equipo.",
        "Die GPU-Anzeige wird nicht gezeigt, daher gibt es für den Grafikchip dieses Computers keine Temperaturwarnung.",
        "Le compteur GPU n'est pas affiché. Il n'y a donc pas d'avertissement de température pour la puce graphique de cet ordinateur.",
        "GPU メーターが表示されていないため、このコンピューターのグラフィックス チップの温度の警告は出ません。",
    ],
    [
        "The CPU and GPU meters are not shown, so there is no temperature warning for this computer.",
        "CPU 和 GPU 仪表未显示，因此没有这台电脑的温度警告。",
        "Los medidores de CPU y GPU no se muestran, así que no hay advertencia de temperatura para este equipo.",
        "Die CPU- und die GPU-Anzeige werden nicht gezeigt, daher gibt es für diesen Computer keine Temperaturwarnung.",
        "Les compteurs CPU et GPU ne sont pas affichés. Il n'y a donc pas d'avertissement de température pour cet ordinateur.",
        "CPU と GPU のメーターが表示されていないため、このコンピューターの温度の警告は出ません。",
    ],
    [
        "A computer does not answer",
        "电脑没有响应",
        "Un equipo no responde",
        "Ein Computer antwortet nicht",
        "Un ordinateur ne répond pas",
        "コンピューターが応答しない",
    ],
    [
        "A drive is low on space",
        "驱动器空间不足",
        "Una unidad tiene poco espacio",
        "Laufwerk: wenig Speicherplatz",
        "Un lecteur manque d'espace",
        "ドライブの空き容量が少ない",
    ],
    [
        "A disk or RAID has a problem",
        "磁盘或 RAID 有问题",
        "Un disco o RAID tiene un problema",
        "Ein Datenträger oder RAID hat ein Problem",
        "Un disque ou un RAID a un problème",
        "ディスクまたは RAID に問題がある",
    ],
    [
        "A container failed",
        "容器出错",
        "Un contenedor falló",
        "Ein Container ist ausgefallen",
        "Un conteneur a échoué",
        "コンテナーに異常がある",
    ],
    [
        "A chip is too hot, from",
        "芯片过热，温度达到",
        "Un chip demasiado caliente, desde",
        "Ein Chip ist zu heiß, ab",
        "Une puce est trop chaude, dès",
        "チップが高温 (この温度から)",
    ],
    [
        "A service or program stopped",
        "服务或程序已停止",
        "Un servicio o programa se detuvo",
        "Dienst oder Programm läuft nicht",
        "Un service ou programme est arrêté",
        "サービスやプログラムが止まった",
    ],
    [
        "A laptop is unplugged",
        "笔记本电脑断开电源",
        "Un portátil está desenchufado",
        "Laptop nicht am Stromnetz",
        "Un portable est débranché",
        "ノート PC の電源が外れた",
    ],
    [
        "Choose the computers that give you a notice, and an alert on your phone, when they are unplugged. This does not change the warning about a low battery.",
        "选择哪些电脑在断开电源时向你显示通知，并向你的手机发送提醒。电池电量低的警告不受影响。",
        "Elija los equipos que le dan una notificación, y una alerta en el teléfono, cuando están desenchufados. Esto no cambia la advertencia de batería baja.",
        "Wählen Sie die Computer, zu denen Sie eine Benachrichtigung und einen Hinweis auf dem Handy bekommen, wenn sie nicht am Stromnetz sind. Die Warnung vor fast leerem Akku bleibt gleich.",
        "Choisissez les ordinateurs pour lesquels vous recevez une notification, et une alerte sur votre téléphone, quand ils sont débranchés. Cela ne change pas l'avertissement de batterie faible.",
        "電源が外れたときに知らせるコンピューターを選びます。Windows の通知と、スマホへの通知で知らせます。バッテリー残量が少ないときの警告は、ここでは変わりません。",
    ],
    [
        "The power is out (UPS)",
        "停电（UPS）",
        "Corte de corriente (UPS o SAI)",
        "Der Strom ist ausgefallen (USV)",
        "Coupure de courant (onduleur)",
        "停電した (UPS)",
    ],
    [
        "A battery is low, from",
        "电池电量低，降至",
        "Una batería baja, desde",
        "Ein Akku ist fast leer, ab",
        "Une batterie est faible, dès",
        "バッテリー残量が少ない (この値から)",
    ],
    [
        "A battery is worn, below",
        "电池老化，低于",
        "Batería desgastada, por debajo de",
        "Ein Akku ist verschlissen, unter",
        "Une batterie est usée, sous",
        "バッテリーが劣化した (この値未満)",
    ],
    [
        "The network does not answer",
        "网络没有响应",
        "La red no responde",
        "Das Netzwerk antwortet nicht",
        "Le réseau ne répond pas",
        "ネットワークが応答しない",
    ],
    [
        "Antivirus or firewall needs attention",
        "防病毒软件或防火墙需要注意",
        "El antivirus o el firewall requiere atención",
        "Virenschutz oder Firewall braucht Aufmerksamkeit",
        "Antivirus ou pare-feu à vérifier",
        "ウイルス対策またはファイアウォールの確認が必要",
    ],
    ["min", "分钟", "min", "Min.", "min", "分"],
    [
        "sec",
        "秒",
        "s",
        "Sek.",
        "s",
        "秒",
    ],
    [
        "{0} day",
        "{0} 天",
        "{0} día",
        "{0} Tag",
        "{0} jour",
        "{0} 日",
    ],
    [
        "{0} days",
        "{0} 天",
        "{0} días",
        "{0} Tagen",
        "{0} jours",
        "{0} 日",
    ],
    [
        "{0} hour",
        "{0} 小时",
        "{0} hora",
        "{0} Stunde",
        "{0} heure",
        "{0} 時間",
    ],
    [
        "{0} hours",
        "{0} 小时",
        "{0} horas",
        "{0} Stunden",
        "{0} heures",
        "{0} 時間",
    ],
    [
        "{0} minute",
        "{0} 分钟",
        "{0} minuto",
        "{0} Minute",
        "{0} minute",
        "{0} 分",
    ],
    [
        "{0} minutes",
        "{0} 分钟",
        "{0} minutos",
        "{0} Minuten",
        "{0} minutes",
        "{0} 分",
    ],
    [
        "{0} {1}",
        "{0} {1}",
        "{0} y {1}",
        "{0} {1}",
        "{0} {1}",
        "{0}{1}",
    ],
    ["Share these meters", "共享这些仪表", "Compartir estos medidores", "Diese Anzeigen teilen", "Partager ces compteurs", "このメーターを共有"],
    [
        "Type the addresses at which up to sixteen other computers share their meters. If the place you chose has no space, the meters move to where there is some. Click them or the icon to see all in a panel.",
        "输入其他电脑共享仪表所用的地址，最多十六台。如果所选位置空间不足，仪表会移到有空间的地方。单击仪表或图标，可在面板中查看所有电脑。",
        "Escriba las direcciones donde hasta dieciséis equipos más comparten sus medidores. Si no caben en el lugar elegido, van a otro con espacio. Haga clic en ellos o en el icono para ver todos en un panel.",
        "Adressen von bis zu sechzehn Computern, die ihre Anzeigen teilen. Fehlt am gewählten Ort Platz, rücken die Anzeigen dorthin, wo Platz ist. Ein Klick darauf oder auf das Symbol zeigt alle in der Übersicht.",
        "Saisissez jusqu'à 16 adresses où d'autres ordinateurs partagent leurs compteurs. Sans place à l'endroit choisi, les compteurs vont là où il y en a. Cliquez dessus ou sur l'icône pour tout voir dans un panneau.",
        "メーターを共有しているほかのコンピューターのアドレスを、16 台まで入力します。選んだ位置に空きがないときは、空きのある所に移ります。メーターかアイコンをクリックすると、すべてをパネルで見られます。",
    ],
    ["A&t", "地址(&T)", "E&n", "&Unter", "&À", "アドレス(&T)"],
    ["Contact us", "联系我们", "Contacto", "Kontakt", "Nous contacter", "お問い合わせ"],
    ["such as 100.64.0.5:8770", "例如 100.64.0.5:8770", "como 100.64.0.5:8770", "z. B. 100.64.0.5:8770", "par ex. 100.64.0.5:8770", "例: 100.64.0.5:8770"],
    ["Open the log &folder", "打开日志文件夹(&F)", "Abrir la carpe&ta", "Protokoll&ordner öffnen", "Ouvrir le &dossier", "ログ フォルダーを開く(&F)"],
    ["Save", "保存", "Guardar", "Speichern", "Enregistrer", "保存"],
    ["What you typed is not saved yet. Do you want to save it?", "你输入的内容还没有保存。要保存吗？", "Lo que ha escrito aún no se ha guardado. ¿Desea guardarlo?", "Ihre Eingabe ist noch nicht gespeichert. Möchten Sie sie speichern?", "Ce que vous avez saisi n'est pas encore enregistré. Voulez-vous l'enregistrer ?", "入力した内容はまだ保存されていません。保存しますか?"],
    ["Close", "关闭", "Cerrar", "Schließen", "Fermer", "閉じる"],
    ["Cancel", "取消", "Cancelar", "Abbrechen", "Annuler", "キャンセル"],
    ["less than 0.1 MB", "不到 0.1 MB", "menos de 0.1 MB", "weniger als 0.1 MB", "moins de 0.1 MB", "0.1 MB 未満"],
    [
        "The last check used {0}. A full day of checks uses about {1}.",
        "上次检测用了 {0}。一整天的检测约用 {1}。",
        "La última comprobación usó {0}. Un día entero usa unos {1}.",
        "Die letzte Messung brauchte {0}, ein voller Tag etwa {1}.",
        "Dernière vérification : {0}. Un jour entier : environ {1}.",
        "前回の測定で {0} を使用しました。丸 1 日では約 {1} です。",
    ],
    [
        "Each check uses up to 150 MB. A full day uses at most {0}.",
        "每次检测最多用 150 MB。一整天最多用 {0}。",
        "Cada comprobación usa hasta 150 MB. Al día, {0} como mucho.",
        "Eine Messung braucht bis zu 150 MB, ein Tag höchstens {0}.",
        "Jusqu'à 150 MB par vérification. Un jour entier : au plus {0}.",
        "1 回の測定で最大 150 MB、丸 1 日で最大 {0} を使用します。",
    ],
    [
        "Type a number from 1 to {0}.",
        "请输入 1 到 {0} 之间的数字。",
        "Escriba un número del 1 al {0}.",
        "Geben Sie eine Zahl von 1 bis {0} ein.",
        "Saisissez un nombre de 1 à {0}.",
        "1 から {0} までの数字を入力してください。",
    ],
    [
        "Each day of the log is deleted after that time. The log can grow to about {0}. It uses {1} now.",
        "每天的日志在超过保留时长后会被删除。日志最多可增长到约 {0}。现在占用：{1}。",
        "Cada día del registro se borra después de ese tiempo. El registro puede crecer hasta unos {0}. Ahora usa {1}.",
        "Nach dieser Zeit wird jeder Tag des Protokolls gelöscht. Das Protokoll kann bis zu etwa {0} groß werden. Jetzt belegt es {1}.",
        "Chaque jour du journal est supprimé après cette durée. Le journal peut atteindre environ {0}. Utilisé maintenant : {1}.",
        "この期間を過ぎた日のログは削除されます。ログは最大で約 {0} になります。現在は {1} を使用しています。",
    ],
    ["nothing", "无", "nada", "nichts", "rien", "なし"],
    [
        "Please type a number from 1 to {0}.",
        "请输入 1 到 {0} 之间的数字。",
        "Escriba un número del 1 al {0}.",
        "Bitte geben Sie eine Zahl von 1 bis {0} ein.",
        "Veuillez saisir un nombre de 1 à {0}.",
        "1 から {0} までの数字を入力してください。",
    ],
    [
        "Please type the address of the other computer's page, such as 100.64.0.5:8770, or leave it empty.",
        "请输入另一台电脑网页的地址，例如 100.64.0.5:8770，或留空。",
        "Escriba la dirección de la página del otro equipo, como 100.64.0.5:8770, o déjela vacía.",
        "Bitte geben Sie die Adresse der Seite des anderen Computers ein, zum Beispiel 100.64.0.5:8770, oder lassen Sie das Feld leer.",
        "Veuillez saisir l'adresse de la page de l'autre ordinateur, comme 100.64.0.5:8770, ou laisser la case vide.",
        "別のコンピューターのページのアドレス (例: 100.64.0.5:8770) を入力するか、空のままにしてください。",
    ],
    [
        "Windows did not save every setting. Please try again.",
        "有些设置 Windows 未能保存。请重试。",
        "Windows no guardó todas las opciones. Inténtelo de nuevo.",
        "Windows hat nicht alle Einstellungen gespeichert. Bitte versuchen Sie es erneut.",
        "Windows n'a pas enregistré tous les paramètres. Veuillez réessayer.",
        "Windows が一部の設定を保存できませんでした。もう一度お試しください。",
    ],
    [
        "There is no log yet, so there is no folder to open. The program makes the folder when it starts a log.",
        "还没有日志，因此没有可打开的文件夹。程序开始记录日志时会创建该文件夹。",
        "Todavía no hay registro, así que no hay ninguna carpeta que abrir. El programa crea la carpeta cuando empieza un registro.",
        "Es gibt noch kein Protokoll und daher keinen Ordner zum Öffnen. Das Programm legt den Ordner an, wenn es ein Protokoll beginnt.",
        "Il n'y a pas encore de journal, donc pas de dossier à ouvrir. Le programme crée le dossier quand il commence un journal.",
        "まだログがないため、開くフォルダーもありません。フォルダーは、プログラムがログを始めるときに作ります。",
    ],
    [
        MACHINE,
        "本译文由机器翻译，尚未经母语人士核对。",
        "Traducido por máquina y aún no revisado por un hablante nativo.",
        "Maschinell übersetzt und noch nicht von Muttersprachlern geprüft.",
        "Traduction automatique, pas encore vérifiée par un locuteur natif.",
        "機械翻訳です。ネイティブ スピーカーによる確認はまだです。",
    ],
    // The log window.
    [
        "Taskbar System HUD logs",
        "Taskbar System HUD 日志",
        "Registros de Taskbar System HUD",
        "Taskbar System HUD – Protokolle",
        "Journaux de Taskbar System HUD",
        "Taskbar System HUD のログ",
    ],
    ["Hour", "小时", "Hora", "Stunde", "Heure", "1 時間"],
    ["Day", "日", "Día", "Tag", "Jour", "1 日"],
    ["Week", "周", "Semana", "Woche", "Semaine", "1 週間"],
    ["Month", "月", "Mes", "Monat", "Mois", "1 か月"],
    ["All", "全部", "Todo", "Alles", "Tout", "すべて"],
    ["Zoom in", "放大", "Acercar", "Vergrößern", "Zoom avant", "拡大"],
    ["Zoom out", "缩小", "Alejar", "Verkleinern", "Zoom arrière", "縮小"],
    ["Latest", "最新", "Lo último", "Neueste", "Le plus récent", "最新"],
    ["This computer", "这台电脑", "Este equipo", "Dieser Computer", "Cet ordinateur", "このコンピューター"],
    ["taskbar graphs", "任务栏图表", "barra: gráficos", "Taskleiste: Diagramme", "barre : graphiques", "タスクバーにグラフ"],
    ["taskbar, no graphs", "任务栏，无图表", "barra: sin gráficos", "Taskleiste: nur Werte", "barre : sans graphique", "タスクバー、グラフなし"],
    ["panel only", "仅面板", "solo en el panel", "nur in der Übersicht", "panneau seul", "パネルのみ"],
    ["Where o&n the taskbar", "任务栏上的位置(&N)", "&Lugar en la barra de tareas", "Platz in der Tas&kleiste", "Place dans la &barre des tâches", "タスクバーの位置(&N)"],
    ["taskbar left", "任务栏左侧", "barra: izquierda", "Taskleiste: links", "barre : gauche", "タスクバーの左"],
    ["taskbar center", "任务栏中间", "barra: centro", "Taskleiste: Mitte", "barre : centre", "タスクバーの中央"],
    ["taskbar right", "任务栏右侧", "barra: derecha", "Taskleiste: rechts", "barre : droite", "タスクバーの右"],
    ["Show all computers", "显示所有电脑", "Mostrar todos los equipos", "Alle Computer anzeigen", "Afficher tous les ordinateurs", "すべてのコンピューターを表示"],
    ["All computers", "所有电脑", "Todos los equipos", "Alle Computer", "Tous les ordinateurs", "すべてのコンピューター"],
    ["Keep open", "保持打开", "Mantener abierto", "Geöffnet lassen", "Garder ouvert", "開いたままにする"],
    ["Not answering", "无响应", "No responde", "Antwortet nicht", "Ne répond pas", "応答なし"],
    ["{1} free on {0}", "{0} 可用 {1}", "{1} libres en {0}", "{1} frei auf {0}", "{1} libres sur {0}", "{0} 空き {1}"],
    ["Sharing these meters at {0}", "正在 {0} 共享这些仪表", "Compartiendo estos medidores en {0}", "Diese Anzeigen werden unter {0} geteilt", "Ces compteurs sont partagés à l'adresse {0}", "このメーターを {0} で共有中"],
    [
        "Not sharing: this computer could not use {0} ({1}). It keeps trying. If this stays, please check the address in Settings.",
        "未共享：这台电脑无法使用 {0}（{1}）。它会继续尝试。如果一直这样，请检查“设置”中的地址。",
        "No se comparte: no se pudo usar {0} aquí ({1}). Se sigue intentando. Si no cambia, revise la dirección en Configuración.",
        "Nicht geteilt: {0} ist nicht nutzbar ({1}). Der Computer versucht es weiter. Bleibt das so, prüfen Sie die Adresse in den Einstellungen.",
        "Pas de partage : cet ordinateur n'a pas pu utiliser {0} ({1}). Il réessaie. Si cela dure, voyez l'adresse dans Paramètres.",
        "共有していません: このコンピューターで {0} を使えません ({1})。再試行中です。続くときは [設定] でアドレスを確認してください。",
    ],
    [
        "{0}, another computer whose meters were shown. There are readings for {1}. Average and highest:",
        "{0}，另一台显示过仪表的电脑。有 {1} 的读数。平均值和最高值：",
        "{0}, otro equipo cuyos medidores se mostraban. Las lecturas cubren {1}. Promedio y máximo:",
        "{0}, ein anderer Computer, dessen Anzeigen gezeigt wurden. Messwerte gibt es für {1}. Durchschnitt und Höchstwert:",
        "{0}, un autre ordinateur dont les compteurs étaient affichés. Il y a des mesures pour {1}. Moyenne et maximum :",
        "{0} (メーターを表示していた別のコンピューター)。測定値があるのは {1}です。平均と最高:",
    ],
    [
        "The graphics chip is built into the processor, so its temperature is shown with the CPU.",
        "显卡集成在处理器中，因此它的温度与 CPU 一起显示。",
        "El chip gráfico está integrado en el procesador, así que su temperatura se muestra con la CPU.",
        "Der Grafikchip ist in den Prozessor eingebaut, daher wird seine Temperatur bei der CPU angezeigt.",
        "La puce graphique est intégrée au processeur. Sa température est donc affichée avec celle du CPU.",
        "グラフィックス チップはプロセッサに内蔵されているため、その温度は CPU と一緒に表示されます。",
    ],
    ["Save as CSV", "另存为 CSV", "Guardar como CSV", "Als CSV speichern", "Enregistrer en CSV", "CSV で保存"],
    ["Reading the log.", "正在读取日志。", "Leyendo el registro.", "Das Protokoll wird gelesen.", "Lecture du journal.", "ログを読み込んでいます。"],
    [
        "The first readings will be here in a moment.",
        "第一批读数马上就会出现。",
        "Las primeras lecturas aparecerán en un momento.",
        "Die ersten Messwerte erscheinen gleich hier.",
        "Les premières mesures apparaîtront dans un instant.",
        "最初の測定値はまもなく表示されます。",
    ],
    [
        "There is no log yet. To start one:\n\n1. Right-click the meters.\n2. Choose \"Settings\".\n3. Tick \"Keep a log of the readings\".",
        "还没有日志。要开始记录：\n\n1. 右键单击仪表。\n2. 选择“设置”。\n3. 勾选“记录读数日志”。",
        "Todavía no hay registro. Para empezar uno:\n\n1. Haga clic con el botón derecho en los medidores.\n2. Elija \"Configuración\".\n3. Marque \"Registrar las lecturas\".",
        "Es gibt noch kein Protokoll. So beginnen Sie eines:\n\n1. Klicken Sie mit der rechten Maustaste auf die Anzeigen.\n2. Wählen Sie „Einstellungen“.\n3. Setzen Sie den Haken bei „Messwerte protokollieren“.",
        "Il n'y a pas encore de journal. Pour en commencer un :\n\n1. Faites un clic droit sur les compteurs.\n2. Choisissez « Paramètres ».\n3. Cochez « Tenir un journal des mesures ».",
        "まだログはありません。ログを始めるには:\n\n1. メーターを右クリックします。\n2. [設定] を選びます。\n3. [測定値のログを記録する] をオンにします。",
    ],
    ["Choose a meter above.", "请在上方选择一个仪表。", "Elija un medidor arriba.", "Wählen Sie oben eine Anzeige.", "Choisissez un compteur ci-dessus.", "上でメーターを選んでください。"],
    [
        "The file could not be written.\n\n1. Choose another place.\n2. Try again.",
        "无法写入该文件。\n\n1. 选择其他位置。\n2. 重试。",
        "No se pudo escribir el archivo.\n\n1. Elija otro lugar.\n2. Inténtelo de nuevo.",
        "Die Datei konnte nicht geschrieben werden.\n\n1. Wählen Sie einen anderen Ort.\n2. Versuchen Sie es erneut.",
        "Le fichier n'a pas pu être écrit.\n\n1. Choisissez un autre emplacement.\n2. Réessayez.",
        "ファイルを書き込めませんでした。\n\n1. 別の場所を選びます。\n2. もう一度試します。",
    ],
    [
        "The CSV file is not finished yet. Do you want to close this window now? If you do, the file stays incomplete.",
        "CSV 文件还没有写完。要现在关闭此窗口吗？如果关闭，该文件将不完整。",
        "El archivo CSV aún no está terminado. ¿Desea cerrar esta ventana ahora? Si la cierra, el archivo quedará incompleto.",
        "Die CSV-Datei ist noch nicht fertig. Möchten Sie dieses Fenster jetzt schließen? Dann bleibt die Datei unvollständig.",
        "Le fichier CSV n'est pas encore terminé. Voulez-vous fermer cette fenêtre maintenant ? Si vous la fermez, le fichier restera incomplet.",
        "CSV ファイルはまだ完成していません。今このウィンドウを閉じますか? 閉じると、ファイルは未完成のまま残ります。",
    ],
    [
        "The last file is still being written. Please wait a moment.",
        "上一个文件仍在写入。请稍候。",
        "El último archivo todavía se está escribiendo. Espere un momento.",
        "Die letzte Datei wird noch geschrieben. Bitte warten Sie einen Moment.",
        "Le dernier fichier est encore en cours d'écriture. Veuillez patienter un instant.",
        "前のファイルはまだ書き込み中です。少しお待ちください。",
    ],
    [
        "There are no readings to save yet.",
        "还没有可保存的读数。",
        "Todavía no hay lecturas que guardar.",
        "Es gibt noch keine Messwerte zum Speichern.",
        "Il n'y a pas encore de mesures à enregistrer.",
        "保存できる測定値はまだありません。",
    ],
    ["Comma separated values", "逗号分隔值", "Valores separados por comas", "Kommagetrennte Werte", "Valeurs séparées par des virgules", "コンマ区切り値"],
    [
        "Save the readings in view",
        "保存当前显示的读数",
        "Guardar las lecturas a la vista",
        "Die angezeigten Messwerte speichern",
        "Enregistrer les mesures affichées",
        "表示中の測定値を保存",
    ],
    // The graphs in the log window.
    ["average", "平均", "promedio", "Durchschnitt", "moyenne", "平均"],
    ["in use", "已用", "en uso", "belegt", "utilisée", "使用中"],
    ["load", "负载", "carga", "Auslastung", "charge", "負荷"],
    ["memory", "显存", "memoria", "Speicher", "mémoire", "メモリ"],
    ["down", "下载", "bajada", "Download", "réception", "下り"],
    ["up", "上传", "subida", "Upload", "envoi", "上り"],
    ["top speed", "最高网速", "velocidad máxima", "Höchstgeschw.", "débit maximal", "最高速度"],
    ["highest", "最高", "máximo", "Höchstwert", "maximum", "最高"],
    ["processes", "进程", "procesos", "Prozesse", "processus", "プロセス"],
    // The summary of what is picked on the graphs.
    ["Processes", "进程", "Procesos", "Prozesse", "Processus", "プロセス"],
    [
        "{0} periods selected, {1} in total. There are readings for {2}.",
        "已选择 {0} 个时间段，共 {1}。有 {2} 的读数。",
        "{0} periodos seleccionados, {1} en total. Las lecturas cubren {2}.",
        "{0} Zeiträume ausgewählt, zusammen {1}. Messwerte gibt es für {2}.",
        "{0} périodes sélectionnées, {1} au total. Il y a des mesures pour {2}.",
        "{0} 個の期間を選択、合計 {1}。測定値があるのは {2}です。",
    ],
    [
        "Selected: {0}. There are readings for {1}.",
        "已选择：{0}。有 {1} 的读数。",
        "Seleccionado: {0}. Las lecturas cubren {1}.",
        "Ausgewählt: {0}. Messwerte gibt es für {1}.",
        "Sélection : {0}. Il y a des mesures pour {1}.",
        "選択した期間: {0}。測定値があるのは {1}です。",
    ],
    [
        "{0} periods selected, {1} in total.",
        "已选择 {0} 个时间段，共 {1}。",
        "{0} periodos seleccionados, {1} en total.",
        "{0} Zeiträume ausgewählt, zusammen {1}.",
        "{0} périodes sélectionnées, {1} au total.",
        "{0} 個の期間を選択、合計 {1}。",
    ],
    ["Selected: {0}.", "已选择：{0}。", "Seleccionado: {0}.", "Ausgewählt: {0}.", "Sélection : {0}.", "選択した期間: {0}。"],
    ["There are readings for {0}.", "有 {0} 的读数。", "Las lecturas cubren {0}.", "Messwerte gibt es für {0}.", "Il y a des mesures pour {0}.", "測定値があるのは {0}です。"],
    [
        "There are no readings in the period you selected.",
        "你选择的时间段内没有读数。",
        "No hay lecturas en el periodo que seleccionó.",
        "In dem Zeitraum, den Sie ausgewählt haben, gibt es keine Messwerte.",
        "Il n'y a aucune mesure dans la période que vous avez sélectionnée.",
        "選択した期間に測定値はありません。",
    ],
    [
        "{0}: average {1}, highest {2}",
        "{0}：平均 {1}，最高 {2}",
        "{0}: promedio {1}, máximo {2}",
        "{0}: Durchschnitt {1}, Höchstwert {2}",
        "{0} : moyenne {1}, maximum {2}",
        "{0}: 平均 {1}、最高 {2}",
    ],
    [
        "Power",
        "功耗",
        "Consumo",
        "Stromverbrauch",
        "Puissance",
        "消費電力",
    ],
    [
        "Measured for the whole computer, by its battery or its own power meter.",
        "整台电脑的实测值，来自电池或电脑自带的功率计。",
        "Medido para todo el equipo, por su batería o su propio medidor de consumo.",
        "Für den ganzen Computer gemessen, von seinem Akku oder seinem eigenen Strommesser.",
        "Mesuré pour tout l'ordinateur, par sa batterie ou son propre wattmètre.",
        "コンピューター全体の実測値です (バッテリーまたは内蔵の電力計による)。",
    ],
    [
        "Estimated: the processor and graphics report the power they use. The rest was learned while on battery.",
        "估算值：处理器和显卡报告自身的功耗。其余部分由电池供电时的数据推算。",
        "Estimado: el procesador y el chip gráfico informan de su consumo. El resto se aprendió al usar la batería.",
        "Geschätzt: Prozessor und Grafik melden ihren Verbrauch. Der Rest wurde im Akkubetrieb gelernt.",
        "Estimé : le processeur et la puce graphique indiquent leur consommation. Le reste a été appris sur batterie.",
        "推定値: プロセッサとグラフィックスは、使った電力を報告します。残りは、バッテリー動作中に学習した値です。",
    ],
    [
        "Estimated: the processor and graphics report the power they use. The rest is a typical amount.",
        "估算值：处理器和显卡报告自身的功耗。其余部分为典型值。",
        "Estimado: el procesador y el chip gráfico informan de su consumo. El resto es una cantidad típica.",
        "Geschätzt: Prozessor und Grafik melden ihren Verbrauch. Der Rest ist ein typischer Wert.",
        "Estimé : le processeur et la puce graphique indiquent leur consommation. Le reste est une valeur typique.",
        "推定値: プロセッサとグラフィックスは、使った電力を報告します。残りは標準的な値です。",
    ],
    [
        "Rough estimate: it is worked out only from how busy the processor is. Nothing is measured.",
        "粗略估算：仅根据处理器的繁忙程度推算。没有任何实测。",
        "Estimación aproximada: se calcula solo a partir de la carga del procesador. No se mide nada.",
        "Grobe Schätzung: Sie wird nur aus der Auslastung des Prozessors berechnet. Nichts ist gemessen.",
        "Estimation grossière, calculée seulement d'après la charge du processeur. Rien n'est mesuré.",
        "大まかな推定値: プロセッサの負荷だけから計算しています。実際に測定した値ではありません。",
    ],
    [
        "Worked out in more than one way: measured, or estimated from the chips or the processor's load.",
        "得出方式不止一种：实测，或根据芯片或处理器负载估算。",
        "Obtenido de más de una forma: medido, o estimado a partir de los chips o de la carga del procesador.",
        "Auf mehrere Arten ermittelt: gemessen, oder aus den Chips oder der Auslastung des Prozessors geschätzt.",
        "Obtenu de plusieurs façons : mesuré, ou estimé d'après les puces ou la charge du processeur.",
        "複数の方法で求めた値です。実測か、チップまたはプロセッサの負荷からの推定です。",
    ],
    [
        "Energy used: about {0}",
        "用电量：约 {0}",
        "Energía usada: unos {0}",
        "Verbrauchte Energie: etwa {0}",
        "Énergie utilisée : environ {0}",
        "使用電力量: 約 {0}",
    ],
    [
        "Energy used in the {1} with a power reading: about {0}",
        "有功耗读数的 {1} 内的用电量：约 {0}",
        "Energía usada en el tiempo con lectura de consumo ({1}): unos {0}",
        "Verbrauchte Energie: etwa {0} (Stromverbrauch bekannt für {1})",
        "Énergie utilisée pendant les {1} avec une mesure de puissance : environ {0}",
        "消費電力の値がある {1}の使用電力量: 約 {0}",
    ],
    [
        "Energy used in the time that was logged: about {0}.",
        "有日志记录的时间内的用电量：约 {0}。",
        "Energía usada en el tiempo registrado: unos {0}.",
        "Verbrauchte Energie in der Zeit, die protokolliert wurde: etwa {0}.",
        "Énergie utilisée pendant le temps enregistré dans le journal : environ {0}.",
        "ログに記録した時間の使用電力量: 約 {0}。",
    ],
    [
        "Energy used in the {1} with a power reading: about {0}.",
        "有功耗读数的 {1} 内的用电量：约 {0}。",
        "Energía usada en el tiempo con lectura de consumo ({1}): unos {0}.",
        "Verbrauchte Energie: etwa {0} (Stromverbrauch bekannt für {1}).",
        "Énergie utilisée pendant les {1} avec une mesure de puissance : environ {0}.",
        "消費電力の値がある {1}の使用電力量: 約 {0}。",
    ],
    [
        "Power about {0}",
        "功耗约 {0}",
        "Consumo: unos {0}",
        "Stromverbrauch etwa {0}",
        "Puissance : environ {0}",
        "消費電力 約 {0}",
    ],
    [
        "about {0} used in the period shown",
        "所示时间段内用电约 {0}",
        "unos {0} usados en el periodo que se muestra",
        "etwa {0} im gezeigten Zeitraum verbraucht",
        "environ {0} utilisés pendant la période affichée",
        "表示中の期間の使用量: 約 {0}",
    ],
    [
        "about {0} used in the {1} with a power reading",
        "有功耗读数的 {1} 内用电约 {0}",
        "unos {0} usados en el tiempo con lectura de consumo ({1})",
        "etwa {0} verbraucht (Stromverbrauch bekannt für {1})",
        "environ {0} utilisés pendant les {1} avec une mesure de puissance",
        "消費電力の値がある {1}の使用量: 約 {0}",
    ],
    [
        "There is no power reading here. The processor or a separate graphics card does not report its power, this is a virtual machine, or the log is from before version 1.2.0.",
        "此处没有功耗读数。可能是处理器或独立显卡不报告其功耗，可能这是虚拟机，也可能该日志来自 1.2.0 之前的版本。",
        "Aquí no hay lectura de consumo. El procesador o una tarjeta gráfica aparte no informa de su consumo, esto es una máquina virtual, o el registro es anterior a la versión 1.2.0.",
        "Hier gibt es keinen Wert zum Stromverbrauch. Der Prozessor oder eine separate Grafikkarte meldet ihn nicht, dies ist eine virtuelle Maschine, oder das Protokoll stammt aus der Zeit vor Version 1.2.0.",
        "Il n'y a pas de mesure de puissance ici. Le processeur ou une carte graphique séparée n'indique pas sa consommation, cet ordinateur est une machine virtuelle, ou le journal date d'avant la version 1.2.0.",
        "ここには消費電力の値がありません。プロセッサか独立したグラフィックス カードが消費電力を報告していないか、仮想マシンであるか、バージョン 1.2.0 より前のログです。",
    ],
    [
        "Downloaded about {0}, uploaded about {1}",
        "下载约 {0}，上传约 {1}",
        "Descargados unos {0}, subidos unos {1}",
        "Etwa {0} heruntergeladen, etwa {1} hochgeladen",
        "Environ {0} reçus, environ {1} envoyés",
        "ダウンロード約 {0}、アップロード約 {1}",
    ],
    [
        "Each computer has its own colour, and the lines can overlap.",
        "每台电脑各有自己的颜色，线条可能重叠。",
        "Cada equipo tiene su propio color, y las líneas pueden superponerse.",
        "Jeder Computer hat seine eigene Farbe, und die Linien können sich überdecken.",
        "Chaque ordinateur a sa propre couleur, et les lignes peuvent se superposer.",
        "コンピューターごとに色が違います。線は重なることがあります。",
    ],
    [
        "Press Alt to see the keyboard shortcuts.",
        "按 Alt 键可显示键盘快捷键。",
        "Presione Alt para ver los atajos de teclado.",
        "Drücken Sie Alt, um die Tastenkürzel zu sehen.",
        "Appuyez sur Alt pour voir les raccourcis clavier.",
        "Alt キーを押すとキーボード ショートカットが表示されます。",
    ],
    [
        "Hold Shift and drag to select a period, with Ctrl to add more. Esc clears it.",
        "按住 Shift 并拖动可选择时间段，再按住 Ctrl 可添加更多。按 Esc 清除选择。",
        "Arrastre con Mayús para seleccionar un periodo, y también con Ctrl para añadir más. Esc quita la selección.",
        "Umschalt halten und ziehen: Zeitraum auswählen, mit Strg weitere. Esc hebt die Auswahl auf.",
        "Maintenez Maj et faites glisser pour sélectionner une période, avec Ctrl pour en ajouter. Échap efface la sélection.",
        "Shift を押しながらドラッグで期間を選択、Ctrl も押すと追加。Esc で解除。",
    ],
    ["{0}, {1} to {2}", "{0}，{1} 至 {2}", "{0}, de {1} a {2}", "{0}, {1} bis {2}", "{0}, de {1} à {2}", "{0} {1}～{2}"],
    ["{0}, {1} to {2}, {3}", "{0} {1} 至 {2} {3}", "{0}, {1} a {2}, {3}", "{0}, {1} bis {2}, {3}", "{0}, {1} au {2}, {3}", "{0} {1}～{2} {3}"],
    ["{0} to {1}", "{0} 至 {1}", "{0} a {1}", "{0} bis {1}", "{0} au {1}", "{0}～{1}"],
    ["ddd d MMM", "M月d日 ddd", "ddd d MMM", "ddd d. MMM", "ddd d MMM", "M月d日 (ddd)"],
    ["ddd d MMM yyyy", "yyyy年M月d日 ddd", "ddd d MMM yyyy", "ddd d. MMM yyyy", "ddd d MMM yyyy", "yyyy年M月d日 (ddd)"],
    ["MMM yyyy", "yyyy年M月", "MMM yyyy", "MMM yyyy", "MMM yyyy", "yyyy年M月"],
    ["Not connected", "未连接", "Sin conexión", "Nicht verbunden", "Non connecté", "未接続"],
    ["Ethernet", "以太网", "Ethernet", "Ethernet", "Ethernet", "イーサネット"],
    ["Wi-Fi", "WLAN", "Wi-Fi", "WLAN", "Wi-Fi", "Wi-Fi"],
    ["Mobile", "移动网络", "Móvil", "Mobilfunk", "Mobile", "モバイル"],
    ["Other", "其他", "Otro", "Andere", "Autre", "その他"],
    // The notes that show when the mouse rests on a meter.
    [
        "Download and upload: no reading",
        "下载和上传：无读数",
        "Descarga y subida: sin lectura",
        "Download und Upload: kein Messwert",
        "Réception et envoi : aucune mesure",
        "ダウンロードとアップロード: 測定値なし",
    ],
    [
        "Download {0}\nUpload {1}",
        "下载 {0}\n上传 {1}",
        "Descarga {0}\nSubida {1}",
        "Download {0}\nUpload {1}",
        "Réception {0}\nEnvoi {1}",
        "ダウンロード {0}\nアップロード {1}",
    ],
    ["The other computer", "另一台电脑", "El otro equipo", "Der andere Computer", "L'autre ordinateur", "別のコンピューター"],
    ["{0} processes", "{0} 个进程", "{0} procesos", "{0} Prozesse", "{0} processus", "{0} 個のプロセス"],
    ["{0} GB in use", "已用 {0} GB", "{0} GB en uso", "{0} GB belegt", "{0} GB utilisés", "{0} GB 使用中"],
    ["{0} of {1} GB in use", "已用 {0} / {1} GB", "{0} de {1} GB en uso", "{0} von {1} GB belegt", "{0} sur {1} GB utilisés", "{1} GB 中 {0} GB 使用中"],
    ["{0} GB of graphics memory", "显存 {0} GB", "{0} GB de memoria gráfica", "{0} GB Grafikspeicher", "{0} GB de mémoire graphique", "グラフィックス メモリ {0} GB"],
    [
        "{0} of {1} GB of graphics memory",
        "显存 {0} / {1} GB",
        "{0} de {1} GB de memoria gráfica",
        "{0} von {1} GB Grafikspeicher",
        "{0} sur {1} GB de mémoire graphique",
        "グラフィックス メモリ {1} GB 中 {0} GB",
    ],
    ["Top speed {0}", "最高网速 {0}", "Velocidad máxima {0}", "Höchstgeschwindigkeit {0}", "Débit maximal {0}", "最高速度 {0}"],
    // Installing and removing.
    [
        "Install Taskbar System HUD?\n\nYes: the meters are installed for your Windows account. They start now, and again each time you sign in. You can remove them in Windows Settings, under Apps.\n\nNo: nothing is installed, and the meters open this one time.",
        "要安装 Taskbar System HUD 吗？\n\n是：为你的 Windows 账户安装仪表。仪表现在就会启动，以后你每次登录时也会启动。你可以在 Windows“设置”的“应用”中卸载它们。\n\n否：不安装任何内容，仪表只打开这一次。",
        "¿Instalar Taskbar System HUD?\n\nSí: los medidores se instalan para su cuenta de Windows. Se inician ahora, y otra vez cada vez que inicie sesión. Puede quitarlos en Configuración de Windows, en Aplicaciones.\n\nNo: no se instala nada, y los medidores se abren solo esta vez.",
        "Taskbar System HUD installieren?\n\nJa: Die Anzeigen werden für Ihr Windows-Konto installiert. Sie starten jetzt und danach bei jeder Anmeldung. Sie können sie in den Windows-Einstellungen unter „Apps“ entfernen.\n\nNein: Es wird nichts installiert, und die Anzeigen öffnen sich nur dieses eine Mal.",
        "Installer Taskbar System HUD ?\n\nOui : les compteurs sont installés pour votre compte Windows. Ils démarrent maintenant, puis chaque fois que vous ouvrez votre session. Vous pouvez les désinstaller dans les paramètres de Windows, sous Applications.\n\nNon : rien n'est installé, et les compteurs s'ouvrent cette seule fois.",
        "Taskbar System HUD をインストールしますか?\n\nはい: メーターが、お使いの Windows アカウントにインストールされます。今すぐ起動し、その後はサインインするたびに起動します。Windows の [設定] の [アプリ] で削除できます。\n\nいいえ: 何もインストールされません。メーターは今回だけ開きます。",
    ],
    [
        "Taskbar System HUD could not be installed. A part of it may still be open.\n\n1. Right-click the meters.\n2. Choose \"Close the meters\".\n3. Close the log window, the settings window and any assistant that reads the log.\n4. Try again.\n\nIf you see this again, restart the computer and try once more.",
        "无法安装 Taskbar System HUD。它的某个部分可能仍处于打开状态。\n\n1. 右键单击仪表。\n2. 选择“关闭仪表”。\n3. 关闭日志窗口、设置窗口以及任何读取日志的助手。\n4. 重试。\n\n如果再次看到此消息，请重启电脑，然后重试。",
        "No se pudo instalar Taskbar System HUD. Puede que una parte siga abierta.\n\n1. Haga clic con el botón derecho en los medidores.\n2. Elija \"Cerrar los medidores\".\n3. Cierre la ventana del registro, la ventana de configuración y cualquier asistente que lea el registro.\n4. Inténtelo de nuevo.\n\nSi vuelve a ver este mensaje, reinicie el equipo e inténtelo otra vez.",
        "Taskbar System HUD konnte nicht installiert werden. Vielleicht ist ein Teil davon noch geöffnet.\n\n1. Klicken Sie mit der rechten Maustaste auf die Anzeigen.\n2. Wählen Sie „Anzeigen schließen“.\n3. Schließen Sie das Protokollfenster, das Einstellungsfenster und jeden Assistenten, der das Protokoll liest.\n4. Versuchen Sie es erneut.\n\nWenn Sie diese Meldung wieder sehen, starten Sie den Computer neu und versuchen Sie es noch einmal.",
        "Taskbar System HUD n'a pas pu être installé. Une partie du programme est peut-être encore ouverte.\n\n1. Faites un clic droit sur les compteurs.\n2. Choisissez « Fermer les compteurs ».\n3. Fermez la fenêtre du journal, la fenêtre des paramètres et tout assistant qui lit le journal.\n4. Réessayez.\n\nSi ce message revient, redémarrez l'ordinateur et réessayez.",
        "Taskbar System HUD をインストールできませんでした。一部がまだ開いている可能性があります。\n\n1. メーターを右クリックします。\n2. [メーターを閉じる] を選びます。\n3. ログ ウィンドウ、設定ウィンドウ、ログを読むアシスタントがあれば閉じます。\n4. もう一度試します。\n\nこのメッセージがもう一度表示された場合は、コンピューターを再起動してから試してください。",
    ],
    [
        "Taskbar System HUD is already being installed or removed.\n\n1. If it is asking you something, answer the question. It can be behind another window.\n2. Wait a minute.\n3. Try again.\n\nIf you see this again, restart the computer and try once more.",
        "Taskbar System HUD 正在安装或卸载。\n\n1. 如果它正在向您提问，请回答问题。问题可能在另一个窗口后面。\n2. 等待一分钟。\n3. 重试。\n\n如果再次看到此消息，请重启电脑，然后重试。",
        "Taskbar System HUD ya se está instalando o quitando.\n\n1. Si le está preguntando algo, responda a la pregunta. Puede estar detrás de otra ventana.\n2. Espere un minuto.\n3. Inténtelo de nuevo.\n\nSi vuelve a ver este mensaje, reinicie el equipo e inténtelo otra vez.",
        "Taskbar System HUD wird gerade schon installiert oder entfernt.\n\n1. Wenn Sie dabei etwas gefragt werden, beantworten Sie die Frage. Sie kann hinter einem anderen Fenster liegen.\n2. Warten Sie eine Minute.\n3. Versuchen Sie es erneut.\n\nWenn Sie diese Meldung wieder sehen, starten Sie den Computer neu und versuchen Sie es noch einmal.",
        "Taskbar System HUD est déjà en cours d'installation ou de désinstallation.\n\n1. Si une question vous est posée, répondez-y. Elle peut se trouver derrière une autre fenêtre.\n2. Attendez une minute.\n3. Réessayez.\n\nSi ce message revient, redémarrez l'ordinateur et réessayez.",
        "Taskbar System HUD は、すでにインストール中または削除中です。\n\n1. 質問が表示されている場合は、答えます。質問は別のウィンドウの後ろに隠れていることがあります。\n2. 1 分ほど待ちます。\n3. もう一度試します。\n\nこのメッセージがもう一度表示された場合は、コンピューターを再起動してから試してください。",
    ],
    [
        "Taskbar System HUD was opened from inside another app. What is installed that way can stay hidden inside that app, so nothing was changed.\n\nTo install the meters, open this file in File Explorer:\n{0}",
        "Taskbar System HUD 是从另一个应用内部打开的。以这种方式安装的内容可能只在那个应用内部可见，因此未做任何更改。\n\n要安装仪表，请在文件资源管理器中打开此文件：\n{0}",
        "Taskbar System HUD se abrió desde dentro de otra aplicación. Lo que se instala de esa forma puede quedar oculto dentro de esa aplicación, así que no se cambió nada.\n\nPara instalar los medidores, abra este archivo en el Explorador de archivos:\n{0}",
        "Taskbar System HUD wurde aus einer anderen App heraus geöffnet. Was so installiert wird, kann in dieser App verborgen bleiben. Deshalb wurde nichts geändert.\n\nUm die Anzeigen zu installieren, öffnen Sie diese Datei im Explorer:\n{0}",
        "Taskbar System HUD a été ouvert depuis une autre application. Ce qui est installé de cette façon peut rester caché dans cette application. Rien n'a donc été modifié.\n\nPour installer les compteurs, ouvrez ce fichier dans l'Explorateur de fichiers :\n{0}",
        "Taskbar System HUD は、ほかのアプリの中から開かれました。この方法でインストールした内容は、そのアプリの中に隠れてしまうことがあるため、何も変更しませんでした。\n\nメーターをインストールするには、エクスプローラーでこのファイルを開きます:\n{0}",
    ],
    [
        "Taskbar System HUD was not removed, because the uninstall was started from inside another app. Windows can hide the change inside that app.\n\n1. Restart the computer.\n2. Open Windows Settings.\n3. Choose \"Apps\".\n4. Choose \"Installed apps\".\n5. Find Taskbar System HUD.\n6. Choose \"Uninstall\".",
        "Taskbar System HUD 没有被卸载，因为卸载是从另一个应用内部启动的。Windows 可能会让更改只在那个应用内部可见。\n\n1. 重启电脑。\n2. 打开 Windows 设置。\n3. 选择“应用”。\n4. 选择“安装的应用”。\n5. 找到 Taskbar System HUD。\n6. 选择“卸载”。",
        "No se quitó Taskbar System HUD, porque la desinstalación se inició desde dentro de otra aplicación. Windows puede dejar el cambio oculto dentro de esa aplicación.\n\n1. Reinicie el equipo.\n2. Abra Configuración de Windows.\n3. Elija \"Aplicaciones\".\n4. Elija \"Aplicaciones instaladas\".\n5. Busque Taskbar System HUD.\n6. Elija \"Desinstalar\".",
        "Taskbar System HUD wurde nicht entfernt, weil die Deinstallation aus einer anderen App heraus gestartet wurde. Windows kann die Änderung in dieser App verborgen halten.\n\n1. Starten Sie den Computer neu.\n2. Öffnen Sie die Windows-Einstellungen.\n3. Wählen Sie „Apps“.\n4. Wählen Sie „Installierte Apps“.\n5. Suchen Sie Taskbar System HUD.\n6. Wählen Sie „Deinstallieren“.",
        "Taskbar System HUD n'a pas été désinstallé, car la désinstallation a été lancée depuis une autre application. Windows peut garder la modification cachée dans cette application.\n\n1. Redémarrez l'ordinateur.\n2. Ouvrez les Paramètres de Windows.\n3. Choisissez « Applications ».\n4. Choisissez « Applications installées ».\n5. Cherchez Taskbar System HUD.\n6. Choisissez « Désinstaller ».",
        "アンインストールがほかのアプリの中から開始されたため、Taskbar System HUD は削除されませんでした。Windows では、変更がそのアプリの中に隠れてしまうことがあります。\n\n1. コンピューターを再起動します。\n2. Windows の [設定] を開きます。\n3. [アプリ] を選びます。\n4. [インストールされているアプリ] を選びます。\n5. Taskbar System HUD を探します。\n6. [アンインストール] を選びます。",
    ],
    [
        "Taskbar System HUD is installed, but Windows did not open it. You can try it from the Start menu.",
        "Taskbar System HUD 已安装，但 Windows 未能打开它。你可以从“开始”菜单打开。",
        "Taskbar System HUD está instalado, pero Windows no lo abrió. Puede probar desde el menú Inicio.",
        "Taskbar System HUD ist installiert, aber Windows hat es nicht geöffnet. Sie können es über das Startmenü versuchen.",
        "Taskbar System HUD est installé, mais Windows ne l'a pas ouvert. Vous pouvez essayer de l'ouvrir depuis le menu Démarrer.",
        "Taskbar System HUD はインストールされましたが、Windows が開けませんでした。スタート メニューから開いてみてください。",
    ],
    [
        "The CPU temperature service was not removed. Removing it needs your approval, and it can also fail after that. Do you want to remove the meters without it?\n\nYes: the meters are removed and the service stays. It serves everyone who uses this computer, so this is the right choice if somebody else still wants it.\n\nNo: the meters stay, and you can try again.",
        "CPU 温度服务没有被删除。删除它需要你的批准，批准后也可能失败。要在不删除它的情况下卸载仪表吗？\n\n是：卸载仪表，保留该服务。它为使用这台电脑的所有人服务，因此如果其他人还需要它，这是正确的选择。\n\n否：保留仪表，你可以重试。",
        "No se quitó el servicio de temperatura de la CPU. Quitarlo requiere su permiso, y también puede fallar después de darlo. ¿Desea quitar los medidores sin él?\n\nSí: se quitan los medidores y el servicio se queda. Sirve a todas las personas que usan este equipo, así que es la opción correcta si alguien más todavía lo quiere.\n\nNo: los medidores se quedan y puede intentarlo de nuevo.",
        "Der CPU-Temperaturdienst wurde nicht entfernt. Das Entfernen braucht Ihre Zustimmung und kann auch danach noch fehlschlagen. Möchten Sie die Anzeigen ohne ihn entfernen?\n\nJa: Die Anzeigen werden entfernt, und der Dienst bleibt. Er dient allen, die diesen Computer nutzen. Das ist also die richtige Wahl, wenn jemand anderes ihn noch möchte.\n\nNein: Die Anzeigen bleiben, und Sie können es erneut versuchen.",
        "Le service de température du processeur n'a pas été supprimé. Sa suppression demande votre accord, et elle peut encore échouer après cela. Voulez-vous désinstaller les compteurs sans lui ?\n\nOui : les compteurs sont désinstallés et le service reste. Il sert à toutes les personnes qui utilisent cet ordinateur. C'est donc le bon choix si quelqu'un d'autre veut encore l'utiliser.\n\nNon : les compteurs restent, et vous pouvez réessayer.",
        "CPU 温度サービスは削除されませんでした。削除には承認が必要です。承認しても、削除に失敗することがあります。サービスを残したままメーターを削除しますか?\n\nはい: メーターは削除され、サービスは残ります。このサービスはこのコンピューターを使う全員のためのものなので、ほかの人がまだ使う場合はこちらを選んでください。\n\nいいえ: メーターは残ります。もう一度お試しいただけます。",
    ],
    [
        "Taskbar System HUD was not removed, because a part of it is still in use.\n\n1. Right-click the meters.\n2. Choose \"Close the meters\".\n3. Close the log window, the settings window and any assistant that reads the log.\n4. Try again.\n\nIf you see this again, restart the computer and try once more.",
        "Taskbar System HUD 没有被卸载，因为它的一部分仍在使用中。\n\n1. 右键单击仪表。\n2. 选择“关闭仪表”。\n3. 关闭日志窗口、设置窗口以及任何读取日志的助手。\n4. 重试。\n\n如果再次看到此消息，请重启电脑，然后重试。",
        "No se quitó Taskbar System HUD, porque una parte sigue en uso.\n\n1. Haga clic con el botón derecho en los medidores.\n2. Elija \"Cerrar los medidores\".\n3. Cierre la ventana del registro, la ventana de configuración y cualquier asistente que lea el registro.\n4. Inténtelo de nuevo.\n\nSi vuelve a ver este mensaje, reinicie el equipo e inténtelo otra vez.",
        "Taskbar System HUD wurde nicht entfernt, weil ein Teil davon noch verwendet wird.\n\n1. Klicken Sie mit der rechten Maustaste auf die Anzeigen.\n2. Wählen Sie „Anzeigen schließen“.\n3. Schließen Sie das Protokollfenster, das Einstellungsfenster und jeden Assistenten, der das Protokoll liest.\n4. Versuchen Sie es erneut.\n\nWenn Sie diese Meldung wieder sehen, starten Sie den Computer neu und versuchen Sie es noch einmal.",
        "Taskbar System HUD n'a pas été désinstallé, car une partie est encore utilisée.\n\n1. Faites un clic droit sur les compteurs.\n2. Choisissez « Fermer les compteurs ».\n3. Fermez la fenêtre du journal, la fenêtre des paramètres et tout assistant qui lit le journal.\n4. Réessayez.\n\nSi ce message revient, redémarrez l'ordinateur et réessayez.",
        "Taskbar System HUD の一部がまだ使用中のため、削除されませんでした。\n\n1. メーターを右クリックします。\n2. [メーターを閉じる] を選びます。\n3. ログ ウィンドウ、設定ウィンドウ、ログを読むアシスタントがあれば閉じます。\n4. もう一度試します。\n\nこのメッセージがもう一度表示された場合は、コンピューターを再起動してから試してください。",
    ],
    [
        "Do you want to delete your log as well?\n\nYes: every day of the log is deleted for good, including the days in the archive, the folder where finished days are kept.\n\nNo: the log stays in {0}. If you install the meters again later, they can show it.",
        "要同时删除你的日志吗？\n\n是：永久删除每一天的日志，包括存档中的日志。存档是保存已结束日期日志的文件夹。\n\n否：日志保留在 {0}。以后如果重新安装仪表，仪表可以显示它。",
        "¿Desea borrar también su registro?\n\nSí: todos los días del registro se borran para siempre, también los días archivados, que están en la carpeta donde se guardan los días terminados.\n\nNo: el registro se queda en {0}. Si más adelante vuelve a instalar los medidores, podrán mostrarlo.",
        "Möchten Sie auch Ihr Protokoll löschen?\n\nJa: Alle Tage des Protokolls werden endgültig gelöscht, auch die Tage im Archiv, dem Ordner, in dem fertige Tage aufbewahrt werden.\n\nNein: Das Protokoll bleibt in {0}. Wenn Sie die Anzeigen später wieder installieren, können sie es zeigen.",
        "Voulez-vous aussi supprimer votre journal ?\n\nOui : tous les jours du journal sont supprimés définitivement, y compris ceux de l'archive, le dossier où sont gardés les jours terminés.\n\nNon : le journal reste dans {0}. Si vous réinstallez les compteurs plus tard, ils pourront l'afficher.",
        "ログも削除しますか?\n\nはい: すべての日のログが完全に削除されます。アーカイブ (終わった日のログを保存するフォルダー) の中のログも含みます。\n\nいいえ: ログは {0} に残ります。後でメーターをもう一度インストールすると、また表示できます。",
    ],
    [
        "Taskbar System HUD {0} is already installed. Do you want to replace it with version {1}?\n\nYes: version {1} is installed, and your settings are kept.\n\nNo: nothing is changed, and version {0} opens.",
        "已安装 Taskbar System HUD {0}。要用版本 {1} 替换它吗？\n\n是：安装版本 {1}，并保留你的设置。\n\n否：不做任何更改，打开版本 {0}。",
        "Taskbar System HUD {0} ya está instalado. ¿Desea sustituirlo por la versión {1}?\n\nSí: se instala la versión {1} y se conserva su configuración.\n\nNo: no se cambia nada y se abre la versión {0}.",
        "Taskbar System HUD {0} ist bereits installiert. Möchten Sie es durch Version {1} ersetzen?\n\nJa: Version {1} wird installiert, und Ihre Einstellungen bleiben erhalten.\n\nNein: Es wird nichts geändert, und Version {0} öffnet sich.",
        "Taskbar System HUD {0} est déjà installé. Voulez-vous le remplacer par la version {1} ?\n\nOui : la version {1} est installée, et vos paramètres sont conservés.\n\nNon : rien n'est modifié, et la version {0} s'ouvre.",
        "Taskbar System HUD {0} はすでにインストールされています。バージョン {1} に置き換えますか?\n\nはい: バージョン {1} がインストールされ、設定はそのまま残ります。\n\nいいえ: 何も変更されず、バージョン {0} が開きます。",
    ],
    [
        "Some days of the log could not be deleted. These folders still have days in them, or could not be reached:\n\n{0}\n\n1. If another program uses the days, close it.\n2. If a folder is on a drive that is not connected, connect the drive.\n3. Delete the days that are left in these folders.",
        "有些日期的日志无法删除。以下文件夹中仍有日志，或者无法访问：\n\n{0}\n\n1. 如果其他程序正在使用这些日志，请关闭该程序。\n2. 如果文件夹所在的驱动器没有连接，请连接该驱动器。\n3. 删除这些文件夹中剩下的日志。",
        "Algunos días del registro no se pudieron borrar. En estas carpetas quedan días, o no se pudo acceder a ellas:\n\n{0}\n\n1. Si otro programa usa esos días, ciérrelo.\n2. Si una carpeta está en una unidad que no está conectada, conecte la unidad.\n3. Borre los días que quedan en estas carpetas.",
        "Einige Tage des Protokolls konnten nicht gelöscht werden. In diesen Ordnern sind noch Tage, oder sie waren nicht erreichbar:\n\n{0}\n\n1. Wenn ein anderes Programm die Tage verwendet, schließen Sie es.\n2. Wenn ein Ordner auf einem Laufwerk liegt, das nicht angeschlossen ist, schließen Sie das Laufwerk an.\n3. Löschen Sie die Tage, die noch in diesen Ordnern sind.",
        "Certains jours du journal n'ont pas pu être supprimés. Ces dossiers contiennent encore des jours, ou sont inaccessibles :\n\n{0}\n\n1. Si un autre programme utilise ces jours, fermez-le.\n2. Si un dossier se trouve sur un lecteur qui n'est pas connecté, connectez ce lecteur.\n3. Supprimez les jours qui restent dans ces dossiers.",
        "一部の日のログを削除できませんでした。次のフォルダーには、まだログが残っているか、アクセスできませんでした。\n\n{0}\n\n1. 別のプログラムがログを使用中の場合は、それを閉じます。\n2. フォルダーのあるドライブが接続されていない場合は、接続します。\n3. これらのフォルダーに残っているログを削除します。",
    ],
    [
        "Your log is still there.",
        "你的日志仍然保留着。",
        "Su registro sigue ahí.",
        "Ihr Protokoll ist noch da.",
        "Votre journal est toujours là.",
        "ログはまだ残っています。",
    ],
    [
        "Your log is already deleted.",
        "你的日志已经删除。",
        "Su registro ya se borró.",
        "Ihr Protokoll ist bereits gelöscht.",
        "Votre journal est déjà supprimé.",
        "ログはすでに削除されました。",
    ],
    [
        "The CPU temperature service is already removed.",
        "CPU 温度服务已经删除。",
        "El servicio de temperatura de la CPU ya se quitó.",
        "Der CPU-Temperaturdienst ist bereits entfernt.",
        "Le service de température du processeur est déjà supprimé.",
        "CPU 温度サービスはすでに削除されました。",
    ],
    [
        "The service that shares these meters while nobody is signed in is already removed.",
        "无人登录时共享这些仪表的服务已经删除。",
        "El servicio que comparte estos medidores cuando nadie ha iniciado sesión ya se quitó.",
        "Der Dienst, der diese Anzeigen teilt, wenn niemand angemeldet ist, ist bereits entfernt.",
        "Le service qui partage ces compteurs quand aucune session n'est ouverte est déjà supprimé.",
        "だれもサインインしていないときにこのメーターを共有するサービスは、すでに削除されました。",
    ],
    [
        "CPU, RAM, GPU and network meters on the taskbar",
        "任务栏上的 CPU、内存、GPU 和网络仪表",
        "Medidores de CPU, RAM, GPU y red en la barra de tareas",
        "CPU-, RAM-, GPU- und Netzwerkanzeigen in der Taskleiste",
        "Compteurs CPU, RAM, GPU et réseau dans la barre des tâches",
        "タスクバーの CPU、RAM、GPU、ネットワークのメーター",
    ],
    [
        "Show the processor temperature as well?\n\nYes: a small Windows service is added to this computer. A service is a program that runs in the background. This one takes the temperature from Intel's own service and passes it to the meters. Windows will ask for your approval once. If Intel's service gives no temperature here, nothing is added.\n\nNo: nothing is added. While the meters show no processor temperature, you can add it later:\n1. Right-click the meters.\n2. Open \"Temperature\".",
        "也要显示处理器温度吗？\n\n是：在这台电脑上添加一个小型 Windows 服务。服务是在后台运行的程序。这个服务从 Intel 自己的服务获取温度，并传给仪表。Windows 会请求你批准一次。如果 Intel 的服务在这台电脑上不提供温度，则不添加任何内容。\n\n否：不添加任何内容。只要仪表没有显示处理器温度，你以后仍可添加：\n1. 右键单击仪表。\n2. 打开“温度”。",
        "¿Mostrar también la temperatura del procesador?\n\nSí: se añade a este equipo un pequeño servicio de Windows. Un servicio es un programa que funciona en segundo plano. Este recibe la temperatura desde el servicio propio de Intel y la pasa a los medidores. Windows le pedirá permiso una vez. Si el servicio de Intel no da ninguna temperatura en este equipo, no se añade nada.\n\nNo: no se añade nada. Mientras los medidores no muestren la temperatura del procesador, puede añadirlo más tarde:\n1. Haga clic con el botón derecho en los medidores.\n2. Abra \"Temperatura\".",
        "Auch die Prozessortemperatur anzeigen?\n\nJa: Auf diesem Computer wird ein kleiner Windows-Dienst hinzugefügt. Ein Dienst ist ein Programm, das im Hintergrund läuft. Dieser übernimmt die Temperatur von Intels eigenem Dienst und gibt sie an die Anzeigen weiter. Windows fragt einmal nach Ihrer Zustimmung. Wenn Intels Dienst hier keine Temperatur liefert, wird nichts hinzugefügt.\n\nNein: Es wird nichts hinzugefügt. Solange die Anzeigen keine Prozessortemperatur zeigen, können Sie den Dienst später hinzufügen:\n1. Klicken Sie mit der rechten Maustaste auf die Anzeigen.\n2. Öffnen Sie „Temperatur“.",
        "Afficher aussi la température du processeur ?\n\nOui : un petit service Windows est ajouté à cet ordinateur. Un service est un programme qui fonctionne en arrière-plan. Celui-ci prend la température auprès du service d'Intel et la transmet aux compteurs. Windows demandera votre accord une fois. Si le service d'Intel ne donne aucune température ici, rien n'est ajouté.\n\nNon : rien n'est ajouté. Tant que les compteurs n'affichent pas la température du processeur, vous pouvez l'ajouter plus tard :\n1. Faites un clic droit sur les compteurs.\n2. Ouvrez « Température ».",
        "プロセッサの温度も表示しますか?\n\nはい: このコンピューターに小さな Windows サービスを追加します。サービスとは、バックグラウンドで動くプログラムです。このサービスは、Intel のサービスから温度を受け取ってメーターに渡します。Windows が一度だけ承認を求めます。Intel のサービスがこのコンピューターで温度を返さない場合は、何も追加しません。\n\nいいえ: 何も追加しません。メーターにプロセッサの温度が表示されていない間は、後で追加できます:\n1. メーターを右クリックします。\n2. [温度] を開きます。",
    ],
    [
        "Taskbar System HUD could not be installed. The meters that are open now were started as an administrator, and this setup is not allowed to close them.\n\n1. Right-click the meters on the taskbar.\n2. Choose \"Close the meters\".\n3. Open this file again.",
        "无法安装 Taskbar System HUD。当前打开的仪表是以管理员身份启动的，此安装程序无权关闭它们。\n\n1. 右键单击任务栏上的仪表。\n2. 选择“关闭仪表”。\n3. 再次打开此文件。",
        "No se pudo instalar Taskbar System HUD. Los medidores que están abiertos ahora se iniciaron como administrador, y este instalador no tiene permiso para cerrarlos.\n\n1. Haga clic con el botón derecho en los medidores de la barra de tareas.\n2. Elija \"Cerrar los medidores\".\n3. Abra este archivo de nuevo.",
        "Taskbar System HUD konnte nicht installiert werden. Die geöffneten Anzeigen wurden als Administrator gestartet, und dieses Setup darf sie nicht schließen.\n\n1. Klicken Sie mit der rechten Maustaste auf die Anzeigen in der Taskleiste.\n2. Wählen Sie „Anzeigen schließen“.\n3. Öffnen Sie diese Datei erneut.",
        "Taskbar System HUD n'a pas pu être installé. Les compteurs ouverts en ce moment ont été démarrés en tant qu'administrateur, et ce programme d'installation n'a pas le droit de les fermer.\n\n1. Faites un clic droit sur les compteurs dans la barre des tâches.\n2. Choisissez « Fermer les compteurs ».\n3. Ouvrez de nouveau ce fichier.",
        "Taskbar System HUD をインストールできませんでした。今開いているメーターは管理者として起動されたため、このセットアップでは閉じることができません。\n\n1. タスクバーのメーターを右クリックします。\n2. [メーターを閉じる] を選びます。\n3. このファイルをもう一度開きます。",
    ],
    [
        "Tell me when there is a new version",
        "有新版本时通知我",
        "Avisarme cuando haya una versión nueva",
        "Mich benachrichtigen, wenn es eine neue Version gibt",
        "M'avertir quand il y a une nouvelle version",
        "新しいバージョンが出たら知らせる",
    ],
    // Notes about the program itself (news.rs).
    [
        "Version {0} is out. Click here to open its page.",
        "版本 {0} 已发布。单击此处打开其页面。",
        "Ya está disponible la versión {0}. Haga clic aquí para abrir su página.",
        "Version {0} ist da. Klicken Sie hier, um ihre Seite zu öffnen.",
        "La version {0} est disponible. Cliquez ici pour ouvrir sa page.",
        "バージョン {0} が公開されました。ここをクリックすると、そのページを開きます。",
    ],
    [
        "Taskbar System HUD is already running, but its meters are not on the taskbar.\n\nIf they do not appear within a minute, restart the computer, or do this:\n\n1. End \"Taskbar System HUD\" in Task Manager.\n2. Open it again.",
        "Taskbar System HUD 已在运行，但它的仪表不在任务栏上。\n\n如果一分钟内仍未出现，请重启电脑，或执行以下步骤：\n\n1. 在任务管理器中结束“Taskbar System HUD”。\n2. 再次打开它。",
        "Taskbar System HUD ya está en ejecución, pero sus medidores no están en la barra de tareas.\n\nSi no aparecen en un minuto, reinicie el equipo o haga esto:\n\n1. Finalice \"Taskbar System HUD\" en el Administrador de tareas.\n2. Ábralo de nuevo.",
        "Taskbar System HUD läuft bereits, aber seine Anzeigen sind nicht in der Taskleiste.\n\nWenn sie nicht innerhalb einer Minute erscheinen, starten Sie den Computer neu, oder gehen Sie so vor:\n\n1. Beenden Sie „Taskbar System HUD“ im Task-Manager.\n2. Öffnen Sie es erneut.",
        "Taskbar System HUD est déjà en cours d'exécution, mais ses compteurs ne sont pas dans la barre des tâches.\n\nS'ils n'apparaissent pas d'ici une minute, redémarrez l'ordinateur, ou procédez ainsi :\n\n1. Arrêtez « Taskbar System HUD » dans le Gestionnaire des tâches.\n2. Ouvrez-le de nouveau.",
        "Taskbar System HUD はすでに実行中ですが、メーターがタスクバーにありません。\n\n1 分以内に表示されない場合は、コンピューターを再起動するか、次の操作をしてください:\n\n1. タスク マネージャーで [Taskbar System HUD] を終了します。\n2. もう一度開きます。",
    ],
    [
        "Updated to version {0}.",
        "已更新到版本 {0}。",
        "Versión {0} instalada.",
        "Version {0} installiert.",
        "Version {0} installée.",
        "バージョン {0} に更新しました。",
    ],
    [
        "Finished days of your log now go to Documents, where a service like OneDrive may copy them.",
        "已结束日期的日志现在保存到“文档”，OneDrive 等服务可能会复制它们。",
        "Los días terminados del registro van a Documentos. OneDrive, por ejemplo, puede copiarlos.",
        "Fertige Tage im Protokoll gehen jetzt nach „Dokumente“. Dienste wie OneDrive können sie kopieren.",
        "Les jours finis du journal vont dans Documents. OneDrive, etc. peuvent les copier.",
        "終わった日のログは今は「ドキュメント」に入り、OneDrive などのサービスがコピーすることがあります。",
    ],
    [
        "Battery warnings are on.",
        "电池警告已开启。",
        "Advertencias de batería activadas.",
        "Akkuwarnungen: an.",
        "Avertissements de batterie activés.",
        "バッテリーの警告はオンです。",
    ],
    [
        "Click for Settings.",
        "单击打开设置。",
        "Clic: Configuración.",
        "Klick: Einstellungen.",
        "Clic : Paramètres.",
        "クリックで設定を開きます。",
    ],
    [
        "A newer version is waiting in the Microsoft Store. Click here to open the Store and update.",
        "Microsoft Store 中有新版本。单击此处打开 Store 并更新。",
        "Hay una versión más reciente en Microsoft Store. Haga clic aquí para abrir la tienda y actualizar.",
        "Im Microsoft Store wartet eine neuere Version. Klicken Sie hier, um den Store zu öffnen und zu aktualisieren.",
        "Une version plus récente vous attend dans le Microsoft Store. Cliquez ici pour ouvrir le Store et mettre à jour.",
        "Microsoft Store に新しいバージョンがあります。ここをクリックすると、ストアを開いて更新できます。",
    ],
    // The service's own small program.
    [
        "Add the CPU temperature service?\n\nYes: a small Windows service is added to this computer. A service is a program that runs in the background. This one takes the processor temperature from Intel's own service and passes it to the meters. It starts with Windows. Windows will ask for your approval.\n\nNo: nothing is added.",
        "要添加 CPU 温度服务吗？\n\n是：在这台电脑上添加一个小型 Windows 服务。服务是在后台运行的程序。这个服务从 Intel 自己的服务获取处理器温度，并传给仪表。它随 Windows 启动。Windows 会请求你批准。\n\n否：不添加任何内容。",
        "¿Añadir el servicio de temperatura de la CPU?\n\nSí: se añade a este equipo un pequeño servicio de Windows. Un servicio es un programa que funciona en segundo plano. Este recibe la temperatura del procesador desde el servicio propio de Intel y la pasa a los medidores. Se inicia con Windows. Windows le pedirá permiso.\n\nNo: no se añade nada.",
        "Den CPU-Temperaturdienst hinzufügen?\n\nJa: Auf diesem Computer wird ein kleiner Windows-Dienst hinzugefügt. Ein Dienst ist ein Programm, das im Hintergrund läuft. Dieser übernimmt die Prozessortemperatur von Intels eigenem Dienst und gibt sie an die Anzeigen weiter. Er startet mit Windows. Windows fragt nach Ihrer Zustimmung.\n\nNein: Es wird nichts hinzugefügt.",
        "Ajouter le service de température du processeur ?\n\nOui : un petit service Windows est ajouté à cet ordinateur. Un service est un programme qui fonctionne en arrière-plan. Celui-ci prend la température du processeur auprès du service d'Intel et la transmet aux compteurs. Il démarre avec Windows. Windows demandera votre accord.\n\nNon : rien n'est ajouté.",
        "CPU 温度サービスを追加しますか?\n\nはい: このコンピューターに小さな Windows サービスを追加します。サービスとは、バックグラウンドで動くプログラムです。このサービスは、Intel のサービスからプロセッサの温度を受け取ってメーターに渡します。Windows と同時に起動します。Windows が承認を求めます。\n\nいいえ: 何も追加しません。",
    ],
    [
        "The CPU temperature service is already on this computer. Do you want to remove it?\n\nYes: it is removed. Windows will ask for your approval.\n\nNo: it stays as it is.",
        "这台电脑上已有 CPU 温度服务。要删除它吗？\n\n是：删除该服务。Windows 会请求你批准。\n\n否：保持不变。",
        "El servicio de temperatura de la CPU ya está en este equipo. ¿Desea quitarlo?\n\nSí: se quita. Windows le pedirá permiso.\n\nNo: se queda como está.",
        "Der CPU-Temperaturdienst ist bereits auf diesem Computer. Möchten Sie ihn entfernen?\n\nJa: Er wird entfernt. Windows fragt nach Ihrer Zustimmung.\n\nNein: Er bleibt, wie er ist.",
        "Le service de température du processeur est déjà sur cet ordinateur. Voulez-vous le supprimer ?\n\nOui : il est supprimé. Windows demandera votre accord.\n\nNon : il reste tel quel.",
        "CPU 温度サービスはすでにこのコンピューターにあります。削除しますか?\n\nはい: 削除します。Windows が承認を求めます。\n\nいいえ: そのまま残します。",
    ],
    [
        "The CPU temperature service is added. The meters show the temperature after a few seconds.\n\nTo remove the service, open this file again.",
        "已添加 CPU 温度服务。几秒钟后仪表会显示温度。\n\n要删除该服务，请再次打开此文件。",
        "Se añadió el servicio de temperatura de la CPU. Los medidores muestran la temperatura después de unos segundos.\n\nPara quitar el servicio, abra este archivo de nuevo.",
        "Der CPU-Temperaturdienst wurde hinzugefügt. Die Anzeigen zeigen die Temperatur nach einigen Sekunden.\n\nUm den Dienst zu entfernen, öffnen Sie diese Datei erneut.",
        "Le service de température du processeur est ajouté. Les compteurs affichent la température après quelques secondes.\n\nPour supprimer le service, ouvrez de nouveau ce fichier.",
        "CPU 温度サービスを追加しました。数秒後にメーターに温度が表示されます。\n\nサービスを削除するには、このファイルをもう一度開いてください。",
    ],
    [
        "The CPU temperature service is removed.",
        "已删除 CPU 温度服务。",
        "Se quitó el servicio de temperatura de la CPU.",
        "Der CPU-Temperaturdienst wurde entfernt.",
        "Le service de température du processeur est supprimé.",
        "CPU 温度サービスを削除しました。",
    ],
    [
        "Nothing was added. The temperature comes from Intel's Dynamic Tuning service, and this computer does not have that service.",
        "没有添加任何内容。温度来自 Intel 的 Dynamic Tuning 服务，而这台电脑没有该服务。",
        "No se añadió nada. La temperatura procede del servicio Dynamic Tuning de Intel, y este equipo no tiene ese servicio.",
        "Es wurde nichts hinzugefügt. Die Temperatur kommt von Intels Dienst Dynamic Tuning, und diesen Dienst hat dieser Computer nicht.",
        "Rien n'a été ajouté. La température vient du service Dynamic Tuning d'Intel, et cet ordinateur n'a pas ce service.",
        "何も追加されませんでした。温度は Intel の Dynamic Tuning サービスから取得しますが、このコンピューターにはそのサービスがありません。",
    ],
    [
        "Nothing was changed, because other people who use this computer could change this file where it is now.\n\n1. Move it to a folder of your own, such as Downloads.\n2. Open it again.",
        "没有做任何更改，因为使用这台电脑的其他人可以更改现在这个位置上的文件。\n\n1. 将它移到你自己的文件夹，例如“下载”。\n2. 再次打开它。",
        "No se cambió nada, porque otras personas que usan este equipo podrían cambiar este archivo donde está ahora.\n\n1. Muévalo a una carpeta propia, como Descargas.\n2. Ábralo de nuevo.",
        "Es wurde nichts geändert, weil andere Personen, die diesen Computer nutzen, diese Datei an ihrem jetzigen Ort ändern könnten.\n\n1. Verschieben Sie sie in einen eigenen Ordner, zum Beispiel „Downloads“.\n2. Öffnen Sie sie erneut.",
        "Rien n'a été modifié, car d'autres personnes qui utilisent cet ordinateur pourraient modifier ce fichier là où il se trouve maintenant.\n\n1. Déplacez-le dans un dossier à vous, comme Téléchargements.\n2. Ouvrez-le de nouveau.",
        "今の場所にあるこのファイルは、このコンピューターを使うほかの人も変更できるため、何も変更しませんでした。\n\n1. このファイルを、「ダウンロード」など自分のフォルダーに移動します。\n2. もう一度開きます。",
    ],
    // The Intel CPU temperature service.
    [
        "Nothing was changed, because the program file is no longer where it was when the meters started.\n\n1. Right-click the meters.\n2. Choose \"Close the meters\".\n3. Open the program again.\n4. Try once more.",
        "没有做任何更改，因为程序文件已不在仪表启动时的位置。\n\n1. 右键单击仪表。\n2. 选择“关闭仪表”。\n3. 重新打开程序。\n4. 再试一次。",
        "No se cambió nada, porque el archivo del programa ya no está donde estaba cuando se iniciaron los medidores.\n\n1. Haga clic con el botón derecho en los medidores.\n2. Elija \"Cerrar los medidores\".\n3. Abra el programa de nuevo.\n4. Inténtelo otra vez.",
        "Es wurde nichts geändert, weil die Programmdatei nicht mehr dort ist, wo sie beim Start der Anzeigen war.\n\n1. Klicken Sie mit der rechten Maustaste auf die Anzeigen.\n2. Wählen Sie „Anzeigen schließen“.\n3. Öffnen Sie das Programm wieder.\n4. Versuchen Sie es noch einmal.",
        "Rien n'a été modifié, car le fichier du programme n'est plus là où il était au démarrage des compteurs.\n\n1. Faites un clic droit sur les compteurs.\n2. Choisissez « Fermer les compteurs ».\n3. Ouvrez de nouveau le programme.\n4. Réessayez.",
        "プログラム ファイルが、メーターの起動時にあった場所にないため、何も変更しませんでした。\n\n1. メーターを右クリックします。\n2. [メーターを閉じる] を選びます。\n3. プログラムをもう一度開きます。\n4. もう一度試します。",
    ],
    [
        "Nothing was changed, because other people who use this computer could change the program where it is now. This option needs a place that only you can change.\n\nTo put the program in such a place:\n\n1. Right-click the meters.\n2. Choose \"Install and start when I sign in\".\n3. Try again.",
        "没有做任何更改，因为使用这台电脑的其他人可以更改现在这个位置上的程序。此选项需要一个只有你能更改的位置。\n\n要将程序放到这样的位置：\n\n1. 右键单击仪表。\n2. 选择“安装并在登录时启动”。\n3. 重试。",
        "No se cambió nada, porque otras personas que usan este equipo podrían cambiar el programa donde está ahora. Esta opción necesita un lugar que solo usted pueda cambiar.\n\nPara poner el programa en un lugar así:\n\n1. Haga clic con el botón derecho en los medidores.\n2. Elija \"Instalar e iniciar cuando inicio sesión\".\n3. Inténtelo de nuevo.",
        "Es wurde nichts geändert, weil andere Personen, die diesen Computer nutzen, das Programm an seinem jetzigen Ort ändern könnten. Diese Option braucht einen Ort, den nur Sie ändern können.\n\nSo bringen Sie das Programm an einen solchen Ort:\n\n1. Klicken Sie mit der rechten Maustaste auf die Anzeigen.\n2. Wählen Sie „Installieren und beim Anmelden starten“.\n3. Versuchen Sie es erneut.",
        "Rien n'a été modifié, car d'autres personnes qui utilisent cet ordinateur pourraient modifier le programme là où il se trouve maintenant. Cette option demande un emplacement que vous seul pouvez modifier.\n\nPour placer le programme dans un tel emplacement :\n\n1. Faites un clic droit sur les compteurs.\n2. Choisissez « Installer et démarrer quand j'ouvre ma session ».\n3. Réessayez.",
        "今の場所にあるプログラムは、このコンピューターを使うほかの人も変更できるため、何も変更しませんでした。この機能を使うには、あなただけが変更できる場所にプログラムを置く必要があります。\n\nプログラムをそのような場所に置くには:\n\n1. メーターを右クリックします。\n2. [インストールしてサインイン時に起動] を選びます。\n3. もう一度試します。",
    ],
    [
        "The CPU temperature service could not be removed.\n\n1. Restart Windows.\n2. Try again.",
        "无法删除 CPU 温度服务。\n\n1. 重启 Windows。\n2. 重试。",
        "No se pudo quitar el servicio de temperatura de la CPU.\n\n1. Reinicie Windows.\n2. Inténtelo de nuevo.",
        "Der CPU-Temperaturdienst konnte nicht entfernt werden.\n\n1. Starten Sie Windows neu.\n2. Versuchen Sie es erneut.",
        "Le service de température du processeur n'a pas pu être supprimé.\n\n1. Redémarrez Windows.\n2. Réessayez.",
        "CPU 温度サービスを削除できませんでした。\n\n1. Windows を再起動します。\n2. もう一度試します。",
    ],
    [
        "Nothing was added, because this computer's Intel service did not give a processor temperature.",
        "没有添加任何内容，因为这台电脑的 Intel 服务没有提供处理器温度。",
        "No se añadió nada, porque el servicio de Intel de este equipo no dio una temperatura del procesador.",
        "Es wurde nichts hinzugefügt, weil der Intel-Dienst dieses Computers keine Prozessortemperatur geliefert hat.",
        "Rien n'a été ajouté, car le service Intel de cet ordinateur n'a pas donné de température du processeur.",
        "このコンピューターの Intel のサービスがプロセッサの温度を返さなかったため、何も追加しませんでした。",
    ],
    [
        "The CPU temperature service could not be added, and nothing of it is left on this computer.",
        "无法添加 CPU 温度服务，这台电脑上没有留下它的任何内容。",
        "No se pudo añadir el servicio de temperatura de la CPU, y no queda nada de él en este equipo.",
        "Der CPU-Temperaturdienst konnte nicht hinzugefügt werden, und auf diesem Computer ist nichts von ihm geblieben.",
        "Le service de température du processeur n'a pas pu être ajouté, et il n'en reste rien sur cet ordinateur.",
        "CPU 温度サービスを追加できませんでした。このコンピューターには、このサービスのものは何も残っていません。",
    ],
    [
        "The CPU temperature service was added but gave no reading, so it was removed again.",
        "已添加 CPU 温度服务，但它没有提供读数，因此已将它删除。",
        "Se añadió el servicio de temperatura de la CPU, pero no dio ninguna lectura, así que se quitó.",
        "Der CPU-Temperaturdienst wurde hinzugefügt, lieferte aber keinen Messwert und wurde daher wieder entfernt.",
        "Le service de température du processeur a été ajouté, mais il n'a donné aucune mesure. Il a donc été supprimé.",
        "CPU 温度サービスを追加しましたが、測定値が得られなかったため、削除しました。",
    ],
    [
        "Something went wrong while adding the CPU temperature service. To correct this:\n\n1. Restart Windows.\n2. Wait a minute, and look at the meters. If they show the CPU temperature, you do not need to do anything else.\n3. If they do not, add the service again. If you can only remove it, remove it first and then add it.",
        "添加 CPU 温度服务时出了问题。要解决此问题：\n\n1. 重启 Windows。\n2. 等待一分钟，然后查看仪表。如果仪表显示 CPU 温度，你无需再做任何操作。\n3. 如果没有显示，请重新添加该服务。如果只能删除它，请先删除，然后再添加。",
        "Algo salió mal al añadir el servicio de temperatura de la CPU. Para corregirlo:\n\n1. Reinicie Windows.\n2. Espere un minuto y mire los medidores. Si muestran la temperatura de la CPU, no tiene que hacer nada más.\n3. Si no la muestran, añada el servicio de nuevo. Si solo puede quitarlo, quítelo primero y después añádalo.",
        "Beim Hinzufügen des CPU-Temperaturdienstes ist etwas schiefgegangen. So beheben Sie das:\n\n1. Starten Sie Windows neu.\n2. Warten Sie eine Minute, und sehen Sie sich die Anzeigen an. Wenn sie die CPU-Temperatur zeigen, müssen Sie nichts weiter tun.\n3. Wenn nicht, fügen Sie den Dienst erneut hinzu. Wenn Sie ihn nur entfernen können, entfernen Sie ihn zuerst und fügen Sie ihn dann hinzu.",
        "Un problème est survenu lors de l'ajout du service de température du processeur. Pour le corriger :\n\n1. Redémarrez Windows.\n2. Attendez une minute, puis regardez les compteurs. S'ils affichent la température du processeur, vous n'avez rien d'autre à faire.\n3. Sinon, ajoutez de nouveau le service. Si vous pouvez seulement le supprimer, supprimez-le d'abord, puis ajoutez-le.",
        "CPU 温度サービスの追加中に問題が発生しました。解決するには:\n\n1. Windows を再起動します。\n2. 1 分待ってから、メーターを確認します。CPU 温度が表示されていれば、ほかに何もする必要はありません。\n3. 表示されていなければ、サービスをもう一度追加します。削除しかできない場合は、先に削除してから追加します。",
    ],
    [
        "An earlier CPU temperature service is still closing.\n\n1. Restart Windows.\n2. Try again.",
        "之前的 CPU 温度服务仍在关闭。\n\n1. 重启 Windows。\n2. 重试。",
        "Un servicio de temperatura de la CPU anterior todavía se está cerrando.\n\n1. Reinicie Windows.\n2. Inténtelo de nuevo.",
        "Ein früherer CPU-Temperaturdienst wird noch beendet.\n\n1. Starten Sie Windows neu.\n2. Versuchen Sie es erneut.",
        "Un ancien service de température du processeur est encore en cours de fermeture.\n\n1. Redémarrez Windows.\n2. Réessayez.",
        "以前の CPU 温度サービスがまだ終了していません。\n\n1. Windows を再起動します。\n2. もう一度試します。",
    ],
    // The report, --report.
    [
        "Use --report, --report --hours N, or --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\". The times are local time. Without --to, the report goes up to now. With --report alone, it covers the last 24 hours. The longest period is 366 days.",
        "请使用 --report、--report --hours N，或 --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\"。时间为本地时间。不带 --to 时，报告截至现在。只用 --report 时，报告涵盖最近 24 小时。最长时间段为 366 天。",
        "Use --report, --report --hours N, o --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\". Las horas son locales. Sin --to, el informe llega hasta ahora. Con --report solo, cubre las últimas 24 horas. El periodo más largo es de 366 días.",
        "Verwenden Sie --report, --report --hours N oder --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\". Die Zeiten sind Ortszeit. Ohne --to reicht der Bericht bis jetzt. Mit --report allein umfasst er die letzten 24 Stunden. Der längste Zeitraum ist 366 Tage.",
        "Utilisez --report, --report --hours N, ou --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\". Les heures sont en heure locale. Sans --to, le rapport va jusqu'à maintenant. Avec --report seul, il couvre les dernières 24 heures. La période la plus longue est de 366 jours.",
        "使い方: --report、--report --hours N、または --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\"。時刻は現地時刻です。--to がない場合は、現在までのレポートになります。--report だけの場合は、過去 24 時間のレポートになります。最長の期間は 366 日です。",
    ],
    [
        "The program could not find out where the log is.",
        "程序无法确定日志的位置。",
        "El programa no pudo averiguar dónde está el registro.",
        "Das Programm konnte nicht herausfinden, wo das Protokoll liegt.",
        "Le programme n'a pas pu trouver où est le journal.",
        "プログラムは、ログの場所を確認できませんでした。",
    ],
    [
        "The log has no readings from {0} to {1}.",
        "日志中没有 {0} 至 {1} 的读数。",
        "El registro no tiene lecturas de {0} a {1}.",
        "Das Protokoll hat keine Messwerte von {0} bis {1}.",
        "Le journal n'a aucune mesure du {0} au {1}.",
        "{0} から {1} までの測定値はログにありません。",
    ],
    [
        "Taskbar System HUD, from {0} to {1}, local time.",
        "Taskbar System HUD，{0} 至 {1}，本地时间。",
        "Taskbar System HUD, de {0} a {1}, hora local.",
        "Taskbar System HUD, von {0} bis {1}, Ortszeit.",
        "Taskbar System HUD, du {0} au {1}, heure locale.",
        "Taskbar System HUD、{0} から {1} まで (現地時刻)。",
    ],
    [
        "There are readings for {0} of {1}.",
        "{1} 中有 {0} 的读数。",
        "Las lecturas cubren {0} de {1}.",
        "Messwerte gibt es für {0} von {1}.",
        "Il y a des mesures pour {0} sur {1}.",
        "測定値があるのは、{1}のうち {0}です。",
    ],
    [
        "There are no readings of another computer from {0} to {1}.",
        "从 {0} 到 {1} 没有其他电脑的读数。",
        "No hay lecturas de ningún otro equipo de {0} a {1}.",
        "Von {0} bis {1} gibt es keine Messwerte eines anderen Computers.",
        "Il n'y a aucune mesure d'un autre ordinateur du {0} au {1}.",
        "{0} から {1} までの、ほかのコンピューターの測定値はありません。",
    ],
    [
        "There are no readings of a computer called {0} from {1} to {2}. There are readings of: {3}.",
        "从 {1} 到 {2} 没有名为 {0} 的电脑的读数。有读数的电脑：{3}。",
        "No hay lecturas de ningún equipo llamado {0} de {1} a {2}. Hay lecturas de: {3}.",
        "Von {1} bis {2} gibt es keine Messwerte eines Computers namens {0}. Messwerte gibt es von: {3}.",
        "Il n'y a aucune mesure d'un ordinateur nommé {0} du {1} au {2}. Il y a des mesures de : {3}.",
        "{1} から {2} までの、{0} という名前のコンピューターの測定値はありません。測定値があるのは {3} です。",
    ],
    [
        "The whole period, average and highest:",
        "整个时间段的平均值和最高值：",
        "Todo el periodo, promedio y máximo:",
        "Der ganze Zeitraum, Durchschnitt und Höchstwert:",
        "Toute la période, moyenne et maximum :",
        "期間全体の平均と最高:",
    ],
    ["CPU temperature", "CPU 温度", "Temperatura de la CPU", "CPU-Temperatur", "Température du processeur", "CPU 温度"],
    ["GPU memory", "GPU 显存", "Memoria de la GPU", "GPU-Speicher", "Mémoire GPU", "GPU メモリ"],
    ["GPU temperature", "GPU 温度", "Temperatura de la GPU", "GPU-Temperatur", "Température du GPU", "GPU 温度"],
    [
        "{0}: {1} {2}, highest {3} {2}",
        "{0}：{1} {2}，最高 {3} {2}",
        "{0}: {1} {2}, máximo {3} {2}",
        "{0}: {1} {2}, Höchstwert {3} {2}",
        "{0} : {1} {2}, maximum {3} {2}",
        "{0}: {1} {2}、最高 {3} {2}",
    ],
    ["{0}: not in the log", "{0}：日志中没有", "{0}: no está en el registro", "{0}: nicht im Protokoll", "{0} : absent du journal", "{0}: ログにありません"],
    [
        "RAM at {0}% or more: {1}",
        "内存达到 {0}% 或以上：{1}",
        "RAM al {0}% o más: {1}",
        "RAM bei {0} % oder mehr: {1}",
        "RAM à {0} % ou plus : {1}",
        "RAM が {0}% 以上: {1}",
    ],
    [
        "By the hour, average/highest (- means no reading):",
        "按小时，平均值/最高值（- 表示没有读数）：",
        "Por horas, promedio/máximo (- significa sin lectura):",
        "Nach Stunden, Durchschnitt/Höchstwert (- heißt kein Messwert):",
        "Par heure, moyenne/maximum (- signifie aucune mesure) :",
        "1 時間ごとの平均/最高 (- は測定値なし):",
    ],
    [
        "By the day, average/highest (- means no reading):",
        "按天，平均值/最高值（- 表示没有读数）：",
        "Por días, promedio/máximo (- significa sin lectura):",
        "Nach Tagen, Durchschnitt/Höchstwert (- heißt kein Messwert):",
        "Par jour, moyenne/maximum (- signifie aucune mesure) :",
        "1 日ごとの平均/最高 (- は測定値なし):",
    ],
    [
        "start | minutes read | CPU % | CPU C | RAM % | GPU % | GPU memory % | GPU C | processes | W",
        "开始 | 读取分钟数 | CPU % | CPU C | 内存 % | GPU % | GPU 显存 % | GPU C | 进程 | W",
        "inicio | minutos con lecturas | CPU % | CPU C | RAM % | GPU % | memoria GPU % | GPU C | procesos | W",
        "Beginn | Minuten mit Messwerten | CPU % | CPU C | RAM % | GPU % | GPU-Speicher % | GPU C | Prozesse | W",
        "début | minutes mesurées | CPU % | CPU C | RAM % | GPU % | mémoire GPU % | GPU C | processus | W",
        "開始 | 測定時間 (分) | CPU % | CPU C | RAM % | GPU % | GPU メモリ % | GPU C | プロセス | W",
    ],
    [
        "{0} by the hour, average/highest (- means no reading):",
        "{0} 按小时，平均值/最高值（- 表示没有读数）：",
        "{0} por horas, promedio/máximo (- significa sin lectura):",
        "{0} nach Stunden, Durchschnitt/Höchstwert (- heißt kein Messwert):",
        "{0} par heure, moyenne/maximum (- signifie aucune mesure) :",
        "{0} の 1 時間ごとの平均/最高 (- は測定値なし):",
    ],
    [
        "{0} by the day, average/highest (- means no reading):",
        "{0} 按天，平均值/最高值（- 表示没有读数）：",
        "{0} por días, promedio/máximo (- significa sin lectura):",
        "{0} nach Tagen, Durchschnitt/Höchstwert (- heißt kein Messwert):",
        "{0} par jour, moyenne/maximum (- signifie aucune mesure) :",
        "{0} の 1 日ごとの平均/最高 (- は測定値なし):",
    ],
    [
        "start | minutes read | CPU % | CPU C | RAM % | GPU % | GPU C | processes | W",
        "开始 | 读取分钟数 | CPU % | CPU C | 内存 % | GPU % | GPU C | 进程 | W",
        "inicio | minutos con lecturas | CPU % | CPU C | RAM % | GPU % | GPU C | procesos | W",
        "Beginn | Minuten mit Messwerten | CPU % | CPU C | RAM % | GPU % | GPU C | Prozesse | W",
        "début | minutes mesurées | CPU % | CPU C | RAM % | GPU % | GPU C | processus | W",
        "開始 | 測定時間 (分) | CPU % | CPU C | RAM % | GPU % | GPU C | プロセス | W",
    ],
    [
        "No gaps of a minute or more.",
        "没有一分钟或更长的读数空缺。",
        "No hay huecos de un minuto o más.",
        "Keine Lücken von einer Minute oder mehr.",
        "Aucune interruption d'une minute ou plus.",
        "測定値のない 1 分以上の空白はありません。",
    ],
    [
        " (the {0} longest of {1})",
        "（{1} 处中最长的 {0} 处）",
        " (los {0} más largos de {1})",
        " (die {0} längsten von {1})",
        " (les {0} plus longues sur {1})",
        " ({1} 件のうち長い {0} 件)",
    ],
    [
        "Gaps of a minute or more{0}. If a gap has no reason beside it, the reason is not known. The computer may have been off or\nasleep, the account signed out, or only the meters or their log turned off.",
        "一分钟或更长的读数空缺{0}。如果旁边没有注明原因，则原因不明。可能是电脑已关机或\n处于睡眠状态、账户已退出登录，或者只是仪表或其日志被关闭。",
        "Huecos de un minuto o más{0}. Si un hueco no tiene una causa al lado, la causa no se conoce. El equipo pudo estar apagado o\nen suspensión, la sesión cerrada, o solo los medidores o su registro desactivados.",
        "Lücken von einer Minute oder mehr{0}. Wenn neben einer Lücke kein Grund steht, ist er nicht bekannt. Vielleicht war der Computer aus oder\nim Energiesparmodus, das Konto abgemeldet, oder nur die Anzeigen oder ihr Protokoll waren ausgeschaltet.",
        "Interruptions d'une minute ou plus{0}. Si aucune raison n'est indiquée à côté d'une interruption, la raison n'est pas connue. L'ordinateur était peut-être éteint ou\nen veille, la session fermée, ou seuls les compteurs ou leur journal étaient désactivés.",
        "測定値のない 1 分以上の空白{0}。横に理由が書かれていない空白は、理由が不明です。コンピューターの電源が切れていたか\nスリープ中だった、アカウントがサインアウトしていた、またはメーターかそのログだけがオフだった可能性があります。",
    ],
    ["{0} to {1} ({2})", "{0} 至 {1}（{2}）", "{0} a {1} ({2})", "{0} bis {1} ({2})", "{0} au {1} ({2})", "{0} ～ {1} ({2})"],
    [
        "The network's name and speed are in the log, but not in this report. The meters' log window shows them.",
        "网络的名称和速度在日志中，但不在此报告中。仪表的日志窗口会显示它们。",
        "El nombre y la velocidad de la red están en el registro, pero no en este informe. La ventana del registro de los medidores los muestra.",
        "Name und Geschwindigkeit des Netzwerks stehen im Protokoll, aber nicht in diesem Bericht. Das Protokollfenster der Anzeigen zeigt sie.",
        "Le nom et la vitesse du réseau sont dans le journal, mais pas dans ce rapport. La fenêtre du journal des compteurs les affiche.",
        "ネットワークの名前と速度はログにありますが、このレポートには含まれません。メーターのログ ウィンドウで確認できます。",
    ],
    ["{0} min", "{0} 分钟", "{0} min", "{0} min", "{0} min", "{0} 分"],
    ["{0} h", "{0} 小时", "{0} h", "{0} h", "{0} h", "{0} 時間"],
    [
        "To see more totals, make the window taller or show fewer graphs.",
        "要查看更多合计，请将窗口调高或减少显示的图表。",
        "Para ver más totales, haga la ventana más alta o muestre menos gráficos.",
        "Um mehr Summen zu sehen, machen Sie das Fenster höher oder zeigen Sie weniger Diagramme.",
        "Pour voir plus de totaux, agrandissez la fenêtre en hauteur ou affichez moins de graphiques.",
        "合計をもっと見るには、ウィンドウを縦に広げるか、表示するグラフを減らしてください。",
    ],
    ["{0} h {1} min", "{0} 小时 {1} 分钟", "{0} h {1} min", "{0} h {1} min", "{0} h {1} min", "{0} 時間 {1} 分"],
    // The diary: diary_text.rs and diary_box.rs.
    ["a day", "1 天", "un día", "einem Tag", "un jour", "1 日"],
    ["{0} weeks", "{0} 周", "{0} semanas", "{0} Wochen", "{0} semaines", "{0} 週間"],
    ["drive {0}", "驱动器 {0}", "la unidad {0}", "Laufwerk {0}", "le lecteur {0}", "ドライブ {0}"],
    ["the disk {0}", "磁盘 {0}", "el disco {0}", "der Datenträger {0}", "le disque {0}", "ディスク {0}"],
    ["the RAID {0}", "RAID {0}", "el RAID {0}", "das RAID {0}", "le RAID {0}", "RAID {0}"],
    ["the container {0}", "容器 {0}", "el contenedor {0}", "der Container {0}", "le conteneur {0}", "コンテナー {0}"],
    ["the {0}'s high temperature", "{0} 过热", "la temperatura alta de la {0}", "die hohe {0}-Temperatur", "la température élevée du {0}", "{0} の高温"],
    ["the power", "电源", "la corriente", "die Stromversorgung", "l'alimentation", "電源"],
    ["the battery", "电池", "la batería", "der Akku", "la batterie", "バッテリー"],
    ["the restart", "重启", "el reinicio", "der Neustart", "le redémarrage", "再起動"],
    ["the updates", "更新", "las actualizaciones", "die Updates", "les mises à jour", "更新プログラム"],
    [
        "drive {0} is low on space ({1} free)",
        "驱动器 {0} 空间不足（可用 {1}）",
        "la unidad {0} tiene poco espacio ({1} libres)",
        "Laufwerk {0} hat wenig Speicherplatz ({1} frei)",
        "le lecteur {0} manque d'espace ({1} libres)",
        "ドライブ {0} の空き容量が少なくなっています (空き {1})",
    ],
    [
        "the disk {0} reports a problem",
        "磁盘 {0} 报告了问题",
        "el disco {0} informa de un problema",
        "der Datenträger {0} meldet ein Problem",
        "le disque {0} signale un problème",
        "ディスク {0} が問題を報告しています",
    ],
    ["the disk {0} is failing", "磁盘 {0} 即将损坏", "el disco {0} está fallando", "der Datenträger {0} droht auszufallen", "le disque {0} tombe en panne", "ディスク {0} が故障しかけています"],
    [
        "the RAID {0} is missing a disk",
        "RAID {0} 缺少一块磁盘",
        "al RAID {0} le falta un disco",
        "dem RAID {0} fehlt ein Datenträger",
        "il manque un disque au RAID {0}",
        "RAID {0} のディスクが 1 台足りません",
    ],
    ["the RAID {0} is not running", "RAID {0} 未运行", "el RAID {0} no está funcionando", "das RAID {0} läuft nicht", "le RAID {0} ne fonctionne pas", "RAID {0} が動作していません"],
    ["the container {0} has a problem", "容器 {0} 有问题", "el contenedor {0} tiene un problema", "der Container {0} hat ein Problem", "le conteneur {0} a un problème", "コンテナー {0} に問題があります"],
    ["the {0} is too hot", "{0} 过热", "la {0} está demasiado caliente", "die {0} ist zu heiß", "le {0} est trop chaud", "{0} が熱くなりすぎています"],
    ["{0} is not running", "{0} 未运行", "{0} no está en ejecución", "{0} läuft nicht", "{0} n'est pas en marche", "{0} が動作していません"],
    ["runs on its battery ({0}%)", "正在使用电池（{0}%）", "funciona con la batería ({0}%)", "läuft im Akkubetrieb ({0} %)", "fonctionne sur sa batterie ({0} %)", "バッテリーで動作中 ({0}%)"],
    [
        "the power is out, and it runs on its UPS ({0}%)",
        "停电了，正在使用 UPS（{0}%）",
        "no hay corriente y funciona con su UPS ({0}%)",
        "läuft wegen Stromausfall mit seiner USV ({0} %)",
        "coupure de courant, fonctionne sur son onduleur ({0} %)",
        "停電中で、UPS で動作しています ({0}%)",
    ],
    ["the battery is low ({0}%)", "电池电量低（{0}%）", "la batería está baja ({0}%)", "der Akku ist fast leer ({0} %)", "la batterie est faible ({0} %)", "バッテリー残量が少なくなっています ({0}%)"],
    [
        "the battery holds only {0}% of the charge it held when new",
        "电池充满后的电量只有全新时的 {0}%",
        "la batería solo guarda el {0}% de la carga que guardaba cuando era nueva",
        "der Akku fasst nur noch {0} % der Ladung, die er neu fasste",
        "la batterie ne stocke que {0} % de la charge qu'elle stockait à l'état neuf",
        "バッテリーの容量は新品時の {0}% しかありません",
    ],
    [
        "the battery holds {0}% of the charge it held when new",
        "电池充满后的电量为全新时的 {0}%",
        "la batería guarda el {0}% de la carga que guardaba cuando era nueva",
        "der Akku fasst {0} % der Ladung, die er neu fasste",
        "la batterie stocke {0} % de la charge qu'elle stockait à l'état neuf",
        "バッテリーの容量は新品時の {0}% です",
    ],
    [
        "a restart is waiting to finish an update",
        "需要重启以完成更新",
        "hay un reinicio pendiente para terminar una actualización",
        "ein Neustart steht aus, um ein Update abzuschließen",
        "un redémarrage est en attente pour terminer une mise à jour",
        "更新を完了するための再起動を待っています",
    ],
    ["updates are waiting ({0})", "有更新等待安装（{0} 个）", "hay actualizaciones pendientes ({0})", "Updates stehen aus ({0})", "des mises à jour sont en attente ({0})", "インストール待ちの更新プログラムがあります ({0})"],
    ["{0} does not answer", "{0} 没有响应", "{0} no responde", "{0} antwortet nicht", "{0} ne répond pas", "{0} が応答しません"],
    [
        "drive {0} has enough space again ({1} free)",
        "驱动器 {0} 的空间重新充足（可用 {1}）",
        "la unidad {0} vuelve a tener espacio suficiente ({1} libres)",
        "Laufwerk {0} hat wieder genug Speicherplatz ({1} frei)",
        "le lecteur {0} a de nouveau assez d'espace ({1} libres)",
        "ドライブ {0} の空き容量が再び十分になりました (空き {1})",
    ],
    [
        "the disk {0} no longer reports a problem",
        "磁盘 {0} 不再报告问题",
        "el disco {0} ya no informa de ningún problema",
        "der Datenträger {0} meldet kein Problem mehr",
        "le disque {0} ne signale plus de problème",
        "ディスク {0} は問題を報告しなくなりました",
    ],
    [
        "the RAID {0} is complete again",
        "RAID {0} 恢复完整",
        "el RAID {0} vuelve a estar completo",
        "das RAID {0} ist wieder vollständig",
        "le RAID {0} est de nouveau complet",
        "RAID {0} のディスクが再びそろいました",
    ],
    [
        "the container {0} no longer has a problem",
        "容器 {0} 不再有问题",
        "el contenedor {0} ya no tiene ningún problema",
        "der Container {0} hat kein Problem mehr",
        "le conteneur {0} n'a plus de problème",
        "コンテナー {0} の問題はなくなりました",
    ],
    [
        "the {0} is no longer too hot, after {1}",
        "{0} 不再过热（持续了 {1}）",
        "la {0} ya no está demasiado caliente, después de {1}",
        "die {0} ist nach {1} nicht mehr zu heiß",
        "le {0} n'est plus trop chaud, après {1}",
        "{0} の高温は {1}で収まりました",
    ],
    ["{0} runs again, after {1}", "{0} 恢复运行（中断了 {1}）", "{0} vuelve a funcionar, después de {1}", "{0} läuft nach {1} wieder", "{0} est de nouveau en marche, après {1}", "{0} が {1}ぶりに動作を再開しました"],
    ["plugged in again, after {0}", "重新接通电源（此前使用电池 {0}）", "enchufado de nuevo, después de {0}", "nach {0} wieder am Stromnetz", "de nouveau branché, après {0}", "{0}ぶりに電源につながりました"],
    ["the power is back, after {0}", "恢复供电（停电 {0}）", "ha vuelto la corriente, después de {0}", "der Strom ist nach {0} wieder da", "le courant est revenu, après {0}", "停電から復旧しました ({0}後)"],
    ["the battery is no longer low", "电池电量不再偏低", "la batería ya no está baja", "der Akku ist nicht mehr fast leer", "la batterie n'est plus faible", "バッテリー残量の少ない状態ではなくなりました"],
    [
        "a restart is no longer waiting, after {0}",
        "不再需要重启（此前等待了 {0}）",
        "ya no hay un reinicio pendiente, después de {0}",
        "nach {0} steht kein Neustart mehr aus",
        "plus aucun redémarrage en attente, après {0}",
        "再起動待ちではなくなりました ({0}後)",
    ],
    [
        "updates are no longer waiting, after {0}",
        "不再有更新等待安装（此前等待了 {0}）",
        "ya no hay actualizaciones pendientes, después de {0}",
        "nach {0} stehen keine Updates mehr aus",
        "plus aucune mise à jour en attente, après {0}",
        "インストール待ちの更新プログラムはなくなりました ({0}後)",
    ],
    [
        "{0} answers again, after {1}",
        "{0} 恢复响应（中断了 {1}）",
        "{0} vuelve a responder, después de {1}",
        "{0} antwortet nach {1} wieder",
        "{0} répond de nouveau, après {1}",
        "{0} が {1}ぶりに応答しました",
    ],
    [
        "{0} (this was already so at the first check)",
        "{0}（第一次检查时已经如此）",
        "{0} (ya era así en la primera comprobación)",
        "{0} (war schon bei der ersten Prüfung so)",
        "{0} (c'était déjà le cas à la première vérification)",
        "{0} (最初の確認の時点で、すでにこの状態でした)",
    ],
    [
        "{0}: no longer there, or no longer watched",
        "{0}：已不存在，或不再监视",
        "{0}: ya no está, o ya no se vigila",
        "{0}: nicht mehr da oder nicht mehr geprüft",
        "{0} : n'est plus là, ou n'est plus surveillé",
        "{0}: なくなったか、監視の対象から外れました",
    ],
    [
        "{0} more times without readings within the hour, {1} in all",
        "这一小时内又有 {0} 次没有读数，共 {1}",
        "{0} veces más sin lecturas en esa hora, {1} en total",
        "in dieser Stunde noch {0}-mal ohne Messwerte, zusammen {1}",
        "encore {0} fois sans mesures dans l'heure, {1} en tout",
        "同じ 1 時間のうちにさらに {0} 回、測定値なし (合計 {1})",
    ],
    [
        "{0}: {1} more times within the hour, {2} in all",
        "{0}：这一小时内又有 {1} 次，共 {2}",
        "{0}: {1} veces más en esa hora, {2} en total",
        "{0}: in dieser Stunde noch {1}-mal, zusammen {2}",
        "{0} : encore {1} fois dans l'heure, {2} en tout",
        "{0}: 同じ 1 時間のうちにさらに {1} 回 (合計 {2})",
    ],
    ["started", "已启动", "se inició", "gestartet", "démarré", "起動しました"],
    [
        "no readings until {0} ({1}): this computer was asleep or off, or the meters or their log were off",
        "直到 {0} 都没有读数（{1}）：这台电脑当时处于睡眠或关机状态，或者仪表或其日志已关闭",
        "sin lecturas hasta {0} ({1}): este equipo estaba en suspensión o apagado, o los medidores o su registro estaban desactivados",
        "keine Messwerte bis {0} ({1}): Dieser Computer war im Energiesparmodus oder ausgeschaltet, oder die Anzeigen oder ihr Protokoll waren ausgeschaltet",
        "aucune mesure jusqu'à {0} ({1}) : cet ordinateur était en veille ou éteint, ou les compteurs ou leur journal étaient désactivés",
        "{0} まで測定値なし ({1}): このコンピューターがスリープ中か電源オフ、またはメーターかそのログがオフでした",
    ],
    [
        "top speed of the connection: {0}",
        "连接的最高网速：{0}",
        "velocidad máxima de la conexión: {0}",
        "Höchstgeschwindigkeit der Verbindung: {0}",
        "débit maximal de la connexion : {0}",
        "接続の最高速度: {0}",
    ],
    ["{0}: {1}", "{0}：{1}", "{0}: {1}", "{0}: {1}", "{0} : {1}", "{0}: {1}"],
    ["{0}, since {1}", "{0}，自 {1} 起", "{0}, desde {1}", "{0}, seit {1}", "{0}, depuis {1}", "{0} ({1} から)"],
    ["{0}, {1}: {2} of {3} free", "{0}，{1}：可用 {2}，共 {3}", "{0}, {1}: {2} libres de {3}", "{0}, {1}: {2} von {3} frei", "{0}, {1} : {2} libres sur {3}", "{0}、{1}: {3} 中 {2} 空き"],
    ["Already so when the day began", "这一天开始时已经如此", "Ya era así al empezar el día", "Schon so, als der Tag begann", "Déjà le cas au début de la journée", "この日が始まる前から続いていたこと"],
    ["What changed", "发生的变化", "Qué cambió", "Was sich geändert hat", "Ce qui a changé", "変わったこと"],
    ["Nothing.", "没有。", "Nada.", "Nichts.", "Rien.", "なし。"],
    ["Free space on the drives", "驱动器的可用空间", "Espacio libre en las unidades", "Freier Speicherplatz auf den Laufwerken", "Espace libre sur les lecteurs", "ドライブの空き容量"],
    [
        "The diary has nothing for this day. It is written only while the log is kept.",
        "变化记录中没有这一天的内容。只有在记录日志时，才会写入变化记录。",
        "El diario no tiene nada de este día. Solo se escribe mientras se lleva el registro.",
        "Das Tagebuch hat nichts zu diesem Tag. Es wird nur geschrieben, solange protokolliert wird.",
        "Le carnet ne contient rien pour ce jour. Il n'est écrit que quand le programme tient le journal.",
        "この日の記録は日誌にありません。日誌は、ログを記録している間だけ書かれます。",
    ],
    [
        "The diary has nothing for this month. It is written only while the log is kept.",
        "变化记录中没有这个月的内容。只有在记录日志时，才会写入变化记录。",
        "El diario no tiene nada de este mes. Solo se escribe mientras se lleva el registro.",
        "Das Tagebuch hat nichts zu diesem Monat. Es wird nur geschrieben, solange protokolliert wird.",
        "Le carnet ne contient rien pour ce mois. Il n'est écrit que quand le programme tient le journal.",
        "この月の記録は日誌にありません。日誌は、ログを記録している間だけ書かれます。",
    ],
    ["{0}, seen from {1}", "{0}（由 {1} 检查）", "{0}, visto desde {1}", "{0}, von {1} aus gesehen", "{0}, vu depuis {1}", "{0} ({1} から確認)"],
    [
        "{0}: always answered (checked on {1} days)",
        "{0}：一直有响应（检查了 {1} 天）",
        "{0}: respondió siempre (se comprobó en {1} días)",
        "{0}: hat immer geantwortet (an {1} Tagen geprüft)",
        "{0} : a toujours répondu (vérifié sur {1} jours)",
        "{0}: いつも応答あり (確認した日数: {1} 日)",
    ],
    ["{0}: once, for {1}", "{0}：1 次，持续 {1}", "{0}: una vez, durante {1}", "{0}: einmal, für die Dauer von {1}", "{0} : une fois, pendant {1}", "{0}: 1 回、{1}"],
    [
        "{0}: {1} times, {2} in all, the longest {3}",
        "{0}：{1} 次，共 {2}，最长 {3}",
        "{0}: {1} veces, {2} en total, la más larga {3}",
        "{0}: {1}-mal, zusammen {2}, am längsten {3}",
        "{0} : {1} fois, {2} en tout, la plus longue {3}",
        "{0}: {1} 回、合計 {2}、最長 {3}",
    ],
    ["    {0} to {1} ({2})", "    {0} 至 {1}（{2}）", "    {0} a {1} ({2})", "    {0} bis {1} ({2})", "    {0} à {1} ({2})", "    {0} から {1} まで ({2})"],
    ["    since {0} ({1})", "    自 {0} 起（{1}）", "    desde {0} ({1})", "    seit {0} ({1})", "    depuis {0} ({1})", "    {0} から ({1})"],
    ["    and {0} more", "    另有 {0} 次", "    y {0} más", "    und {0} weitere", "    et {0} de plus", "    ほか {0} 回"],
    [
        "{0}. If it keeps filling at this rate, it is full in about {1}.",
        "{0}。如果继续以这个速度写入，大约 {1}后会装满。",
        "{0}. Si se sigue llenando a este ritmo, estará llena en aproximadamente {1}.",
        "{0}. Wenn es sich weiter so füllt wie jetzt, ist es in etwa {1} voll.",
        "{0}. S'il continue à se remplir à ce rythme, il sera plein dans environ {1}.",
        "{0}。このペースで増え続けると、約 {1}でいっぱいになります。",
    ],
    ["processor at 90% or more: {0}", "处理器达到 90% 或以上：{0}", "procesador al 90% o más: {0}", "Prozessor bei 90 % oder mehr: {0}", "processeur à 90 % ou plus : {0}", "プロセッサ 90% 以上: {0}"],
    ["memory at 90% or more: {0}", "内存达到 90% 或以上：{0}", "memoria al 90% o más: {0}", "Arbeitsspeicher bei 90 % oder mehr: {0}", "mémoire à 90 % ou plus : {0}", "メモリ 90% 以上: {0}"],
    ["nearly idle: {0}% of the time", "几乎空闲：{0}% 的时间", "casi sin uso: {0}% del tiempo", "fast untätig: {0} % der Zeit", "presque inactif : {0} % du temps", "ほぼ待機中だった時間: {0}%"],
    ["{0}, {1} in the log: {2}", "{0}，日志中有 {1}：{2}", "{0}, {1} en el registro: {2}", "{0}, {1} im Protokoll: {2}", "{0}, {1} dans le journal : {2}", "{0} (ログの記録: {1}): {2}"],
    [
        "{0}: updates have been waiting for {1}. Now waiting: {2}.",
        "{0}：更新已等待安装 {1}。现在有 {2} 个等待安装。",
        "{0}: hay actualizaciones pendientes desde hace {1}. Pendientes ahora: {2}.",
        "{0}: Updates stehen seit {1} aus. Jetzt stehen aus: {2}.",
        "{0} : des mises à jour sont en attente depuis {1}. En attente maintenant : {2}.",
        "{0}: 更新プログラムのインストール待ちが {1}続いています。現在 {2} 件です。",
    ],
    [
        "{0}: a restart has been waiting for {1}.",
        "{0}：重启已等待 {1}。",
        "{0}: hay un reinicio pendiente desde hace {1}.",
        "{0}: Ein Neustart steht seit {1} aus.",
        "{0} : un redémarrage est en attente depuis {1}.",
        "{0}: 再起動待ちが {1}続いています。",
    ],
    ["Waiting now", "正在等待", "Pendiente ahora", "Steht jetzt aus", "En attente maintenant", "現在待っている更新と再起動"],
    [
        "This computer was checking for {0} of this time. Hours in which it was asleep or off do not count as an outage. If something did not answer for less than a minute, that is not counted.",
        "在这段时间里，这台电脑进行检查的时间共 {0}。它睡眠或关机的时间不算中断。如果没有响应的时间不到一分钟，则不计入。",
        "Este equipo estuvo comprobando durante {0} de este tiempo. Las horas en que estuvo en suspensión o apagado no cuentan como corte. Si algo no respondió durante menos de un minuto, no se cuenta.",
        "Dieser Computer hat in dieser Zeit {0} lang geprüft. Stunden, in denen er im Energiesparmodus oder ausgeschaltet war, zählen nicht als Ausfall. Wenn etwas weniger als eine Minute lang nicht geantwortet hat, zählt das nicht.",
        "Cet ordinateur a fait des vérifications pendant {0} de cette période. Les heures où il était en veille ou éteint ne comptent pas comme une coupure. Si quelque chose n'a pas répondu pendant moins d'une minute, ce n'est pas compté.",
        "この期間のうち、このコンピューターが確認していたのは {0}です。スリープ中や電源オフの時間は、応答なしとして数えません。1 分未満の応答なしも数えません。",
    ],
    [
        "The internet counts as not answering only when two addresses do not answer: {0} and {1}.",
        "只有 {0} 和 {1} 这两个地址都没有响应时，才算互联网没有响应。",
        "Solo se cuenta que internet no responde cuando no responden dos direcciones: {0} y {1}.",
        "Das Internet zählt nur dann als ausgefallen, wenn zwei Adressen nicht antworten: {0} und {1}.",
        "Internet n'est compté comme ne répondant pas que si deux adresses ne répondent pas : {0} et {1}.",
        "インターネットを応答なしとするのは、{0} と {1} の 2 つのアドレスがどちらも応答しないときだけです。",
    ],
    [
        "When several computers stopped answering at the same time, this computer's own network may be the reason.",
        "如果几台电脑同时停止响应，原因可能是这台电脑自己的网络。",
        "Cuando varios equipos dejaron de responder al mismo tiempo, la causa puede ser la propia red de este equipo.",
        "Wenn mehrere Computer gleichzeitig nicht mehr geantwortet haben, kann das eigene Netzwerk dieses Computers der Grund sein.",
        "Quand plusieurs ordinateurs ont cessé de répondre en même temps, la cause est peut-être le réseau de cet ordinateur.",
        "複数のコンピューターが同時に応答しなくなったときは、このコンピューター自身のネットワークが原因かもしれません。",
    ],
    ["What did not answer", "哪些没有响应", "Lo que no respondió", "Was nicht geantwortet hat", "Ce qui n'a pas répondu", "応答しなかったもの"],
    ["between {0} and {1}", "在 {0} 和 {1} 之间", "entre {0} y {1}", "zwischen {0} und {1}", "entre {0} et {1}", "{0} から {1} の間"],
    [
        "Top speed of the connection, as measured",
        "测得的连接最高网速",
        "Velocidad máxima de la conexión, según las medidas",
        "Gemessene Höchstgeschwindigkeit der Verbindung",
        "Débit maximal de la connexion, tel que mesuré",
        "測定した接続の最高速度",
    ],
    ["How busy each computer was", "每台电脑的繁忙程度", "Cuánto trabajó cada equipo", "Wie ausgelastet jeder Computer war", "Niveau d'activité de chaque ordinateur", "各コンピューターの忙しさ"],
    [
        "Nearly idle means that the processor and the graphics were at 5% or less.",
        "几乎空闲是指处理器和显卡都在 5% 或以下。",
        "Casi sin uso significa que el procesador y el chip gráfico estaban al 5% o menos.",
        "Fast untätig heißt, dass Prozessor und Grafik zu 5 % oder weniger ausgelastet waren.",
        "Presque inactif veut dire que le processeur et la puce graphique étaient à 5 % ou moins.",
        "「ほぼ待機中」とは、プロセッサとグラフィックスの負荷がどちらも 5% 以下だったことを指します。",
    ],
    ["never", "从未", "nunca", "nie", "jamais", "なし"],
    ["Diary", "变化记录", "Diario", "Tagebuch", "Carnet", "日誌"],
    ["Earlier", "更早", "Anterior", "Früher", "Avant", "前へ"],
    ["Later", "更晚", "Siguiente", "Später", "Après", "次へ"],
    ["Copy the text", "复制文本", "Copiar el texto", "Text kopieren", "Copier le texte", "テキストをコピー"],
    ["{0}: always answered", "{0}：一直有响应", "{0}: respondió siempre", "{0}: hat immer geantwortet", "{0} : a toujours répondu", "{0}: いつも応答あり"],
    [
        "What changed (the newest {0} of {1})",
        "发生的变化（显示最新 {0} 条，共 {1} 条）",
        "Qué cambió (lo más reciente: {0} de {1})",
        "Was sich geändert hat (die neuesten {0} von {1})",
        "Ce qui a changé (les {0} plus récents sur {1})",
        "変わったこと ({1} 件のうち新しい {0} 件)",
    ],
    [
        "started, after it was shut down normally",
        "已启动，此前是正常关机",
        "se inició, después de apagarse con normalidad",
        "gestartet, nachdem er normal heruntergefahren wurde",
        "démarré, après un arrêt normal",
        "起動しました (前回は正常にシャットダウン)",
    ],
    [
        "started, after it stopped without warning (a crash or a power cut)",
        "已启动，此前毫无预兆地停止（崩溃或断电）",
        "se inició, después de pararse sin aviso (un fallo o un corte de luz)",
        "gestartet, nachdem er ohne Vorwarnung ausgefallen war (Absturz oder Stromausfall)",
        "démarré, après un arrêt sans avertissement (plantage ou coupure de courant)",
        "起動しました (前回は突然停止: クラッシュまたは停電)",
    ],
    [
        "started; it is not known how it had stopped",
        "已启动；不清楚此前是如何停止的",
        "se inició; no se sabe cómo se había detenido",
        "gestartet; wie er vorher beendet wurde, ist nicht bekannt",
        "démarré ; on ne sait pas comment il s'était arrêté",
        "起動しました (前回どのように停止したかは不明)",
    ],
    ["the {0}'s temperature", "{0} 的温度", "la temperatura de la {0}", "die {0}-Temperatur", "la température du {0}", "{0} の温度"],
    [
        "the {0}'s temperature is no longer read",
        "无法再读取 {0} 的温度",
        "ya no se lee la temperatura de la {0}",
        "die {0}-Temperatur wird nicht mehr gelesen",
        "la température du {0} n'est plus lue",
        "{0} の温度を読み取れなくなりました",
    ],
    [
        "the {0}'s temperature is read again, after {1}",
        "恢复读取 {0} 的温度（中断了 {1}）",
        "se vuelve a leer la temperatura de la {0}, después de {1}",
        "die {0}-Temperatur wird wieder gelesen, nach {1}",
        "la température du {0} est de nouveau lue, après {1}",
        "{1}後、{0} の温度が再び読み取れるようになりました",
    ],
    [
        "the disk {0} has used {1}% of its rated life",
        "磁盘 {0} 已用额定寿命的 {1}%",
        "el disco {0} ha usado el {1}% de su vida útil prevista",
        "der Datenträger {0} hat {1} % der vorgesehenen Lebensdauer verbraucht",
        "le disque {0} a utilisé {1} % de sa durée de vie prévue",
        "ディスク {0} は定格寿命の {1}% を使いました",
    ],
    ["{0}, {1}: {2}%", "{0}，{1}：{2}%", "{0}, {1}: {2}%", "{0}, {1}: {2} %", "{0}, {1} : {2} %", "{0}、{1}: {2}%"],
    [
        "The rated life is how much use the maker promises that a disk will stand. Many disks work long after 100%, so 100% is not a failure.",
        "额定寿命是制造商承诺磁盘能承受的使用量。许多磁盘超过 100% 后仍能长期工作，因此 100% 并不是故障。",
        "La vida útil prevista es el uso que, según promete el fabricante, aguantará un disco. Muchos discos funcionan mucho después del 100%, así que el 100% no es un fallo.",
        "Die vorgesehene Lebensdauer ist die Nutzung, die ein Datenträger laut Hersteller aushält. Viele Datenträger arbeiten auch nach 100 % noch lange. 100 % sind also kein Ausfall.",
        "La durée de vie prévue est l'utilisation qu'un disque supportera, selon la promesse du fabricant. Beaucoup de disques fonctionnent encore longtemps après 100 %. Atteindre 100 % n'est donc pas une panne.",
        "定格寿命とは、ディスクが耐えられるとメーカーが約束する使用量です。100% を超えても長く動くディスクは多いため、100% は故障ではありません。",
    ],
    [
        "How much of a disk's rated life is used",
        "磁盘额定寿命已用多少",
        "Cuánto de la vida útil prevista de un disco se ha usado",
        "Wie viel der vorgesehenen Lebensdauer eines Datenträgers verbraucht ist",
        "Part déjà utilisée de la durée de vie prévue des disques",
        "ディスクの定格寿命をどれだけ使ったか",
    ],
    [
        "the computer was shut down normally",
        "电脑是正常关机的",
        "el equipo se apagó con normalidad",
        "der Computer wurde normal heruntergefahren",
        "l'ordinateur a été arrêté normalement",
        "コンピューターは正常にシャットダウンされました",
    ],
    [
        "the computer stopped without warning (a crash or a power cut)",
        "电脑毫无预兆地停止（崩溃或断电）",
        "el equipo se paró sin aviso (un fallo o un corte de luz)",
        "der Computer ist ohne Vorwarnung ausgefallen (Absturz oder Stromausfall)",
        "l'ordinateur s'est arrêté sans avertissement (plantage ou coupure de courant)",
        "コンピューターは突然停止しました (クラッシュまたは停電)",
    ],
    ["Sunday", "星期日", "domingo", "Sonntag", "dimanche", "日曜日"],
    ["Monday", "星期一", "lunes", "Montag", "lundi", "月曜日"],
    ["Tuesday", "星期二", "martes", "Dienstag", "mardi", "火曜日"],
    ["Wednesday", "星期三", "miércoles", "Mittwoch", "mercredi", "水曜日"],
    ["Thursday", "星期四", "jueves", "Donnerstag", "jeudi", "木曜日"],
    ["Friday", "星期五", "viernes", "Freitag", "vendredi", "金曜日"],
    ["Saturday", "星期六", "sábado", "Samstag", "samedi", "土曜日"],
    [
        "{0} {1}:00 to {2}:00 ({3}%)",
        "{0} {1}:00 至 {2}:00（{3}%）",
        "{0} de {1}:00 a {2}:00 ({3}%)",
        "{0} {1}:00 bis {2}:00 ({3} %)",
        "{0} de {1}:00 à {2}:00 ({3} %)",
        "{0} {1}:00～{2}:00 ({3}%)",
    ],
    [
        "{0}: much the same at every hour",
        "{0}：每个小时都差不多",
        "{0}: más o menos igual a todas horas",
        "{0}: zu jeder Stunde etwa gleich",
        "{0} : à peu près pareil à toute heure",
        "{0}: どの時間帯もほぼ同じ",
    ],
    [
        "This goes by how busy the processor or the graphics were on average. A quiet hour may still be in use, for example by a backup.",
        "按处理器或显卡的平均繁忙程度计算。空闲的时段仍可能在使用中，例如正在备份。",
        "Esto se basa en la carga promedio del procesador o del chip gráfico. En una hora tranquila el equipo puede estar en uso, por ejemplo por una copia de seguridad.",
        "Grundlage ist, wie stark Prozessor oder Grafik im Durchschnitt ausgelastet waren. Auch in einer ruhigen Stunde kann der Computer in Gebrauch sein, zum Beispiel für eine Datensicherung.",
        "Ceci est basé sur l'activité moyenne du processeur ou de la puce graphique. L'ordinateur peut quand même être utilisé pendant une heure calme, par exemple par une sauvegarde.",
        "プロセッサまたはグラフィックスの平均的な忙しさを基にしています。静かな時間帯でも、バックアップなどで使われていることがあります。",
    ],
    [
        "Quietest hours of the last four weeks",
        "最近四周最空闲的时段",
        "Las horas más tranquilas de las últimas cuatro semanas",
        "Die ruhigsten Stunden der letzten vier Wochen",
        "Les heures les plus calmes des quatre dernières semaines",
        "過去 4 週間で最も静かな時間帯",
    ],
    ["a year ago", "一年前", "hace un año", "vor einem Jahr", "il y a un an", "1 年前"],
    ["three months ago", "三个月前", "hace tres meses", "vor drei Monaten", "il y a trois mois", "3 か月前"],
    [
        "{0}: the {1} is about {2} °C hotter than {3}",
        "{0}：{1} 比{3}高约 {2} °C",
        "{0}: la {1} está unos {2} °C más caliente que {3}",
        "{0}: Die {1} ist etwa {2} °C heißer als {3}",
        "{0} : le {1} est environ {2} °C plus chaud qu'{3}",
        "{0}: {1} の温度は {3}より約 {2} °C 高くなっています",
    ],
    [
        "{0}: the {1} is about {2} °C cooler than {3}",
        "{0}：{1} 比{3}低约 {2} °C",
        "{0}: la {1} está unos {2} °C más fría que {3}",
        "{0}: Die {1} ist etwa {2} °C kühler als {3}",
        "{0} : le {1} est environ {2} °C plus froid qu'{3}",
        "{0}: {1} の温度は {3}より約 {2} °C 低くなっています",
    ],
    [
        "{0}: the {1} is about as warm as {2}",
        "{0}：{1} 与{2}温度差不多",
        "{0}: la {1} está más o menos igual de caliente que {2}",
        "{0}: Die {1} ist etwa so warm wie {2}",
        "{0} : le {1} est à peu près aussi chaud qu'{2}",
        "{0}: {1} の温度は {2}とほぼ同じです",
    ],
    [
        "This compares the last four weeks with four weeks at that earlier time. It uses only hours with the same load. Dust or a worn fan makes a chip hotter, but so does a warmer room.",
        "将最近四周与当时的四周相比，只使用负载相同的小时。灰尘或老化的风扇会让芯片更热，但房间变暖也会。",
        "Aquí se comparan las últimas cuatro semanas con cuatro semanas de aquella época. Solo se usan las horas con la misma carga. El polvo o un ventilador desgastado calientan más un chip, pero una habitación más cálida también.",
        "Hier werden die letzten vier Wochen mit vier Wochen von damals verglichen. Es zählen nur Stunden mit gleicher Auslastung. Staub oder ein verschlissener Lüfter macht einen Chip heißer, ein wärmerer Raum aber auch.",
        "Ceci compare les quatre dernières semaines à quatre semaines de l'époque indiquée. Seules les heures avec la même charge sont utilisées. La poussière ou un ventilateur usé rend une puce plus chaude, mais une pièce plus chaude aussi.",
        "過去 4 週間を、当時の 4 週間と比べています。比べるのは、負荷が同じ時間だけです。ほこりや古くなったファンでチップの温度は上がりますが、部屋が暖かい場合にも上がります。",
    ],
    ["Temperature at the same load", "相同负载下的温度", "Temperatura con la misma carga", "Temperatur bei gleicher Auslastung", "Température à la même charge", "同じ負荷での温度"],
    [
        "nearly idle: {0}% of the time, using about {1}",
        "几乎空闲：{0}% 的时间，用电约 {1}",
        "casi sin uso: {0}% del tiempo, con unos {1} de consumo",
        "fast untätig: {0} % der Zeit, dabei etwa {1} verbraucht",
        "presque inactif : {0} % du temps, avec environ {1} utilisés",
        "ほぼ待機中だった時間: {0}% (使用電力量 約 {1})",
    ],
    [
        "The energy used while idle is an estimate. It counts only the time for which the log has a power reading.",
        "空闲时的用电量是估算值，只计算日志中有功耗读数的时间。",
        "La energía usada mientras un equipo está casi sin uso es una estimación. Solo cuenta el tiempo para el que el registro tiene una lectura de consumo.",
        "Die Energie, die im Leerlauf verbraucht wurde, ist geschätzt. Es zählt nur die Zeit, für die das Protokoll einen Wert zum Stromverbrauch hat.",
        "L'énergie utilisée en période d'inactivité est une estimation. Elle ne compte que le temps pour lequel le journal a une mesure de puissance.",
        "待機中の使用電力量は推定値です。ログに消費電力の値がある時間だけを数えます。",
    ],
    [
        "The log also keeps a diary of what changed. The diary holds the names of your computers and devices.",
        "日志还附有变化记录，记下发生了哪些变化。变化记录中有你的电脑和设备的名称。",
        "El registro lleva también un diario de lo que cambió. El diario contiene los nombres de sus equipos y dispositivos.",
        "Zum Protokoll gehört auch ein Tagebuch darüber, was sich geändert hat. Das Tagebuch enthält die Namen Ihrer Computer und Geräte.",
        "Le journal tient aussi un carnet de ce qui a changé. Ce carnet contient les noms de vos ordinateurs et appareils.",
        "ログには、変わったことを書き留める日誌も付いています。日誌には、コンピューターと機器の名前が入ります。",
    ],
    [
        "nearly idle: {0}% of the time, using about {1} in the {2} with a power reading",
        "几乎空闲：{0}% 的时间，在有功耗读数的 {2} 内用电约 {1}",
        "casi sin uso: {0}% del tiempo, con unos {1} de consumo en el tiempo que tiene lectura ({2})",
        "fast untätig: {0} % der Zeit, dabei etwa {1} verbraucht (Stromverbrauch bekannt für {2})",
        "presque inactif : {0} % du temps, avec environ {1} utilisés pendant les {2} avec une mesure de puissance",
        "ほぼ待機中だった時間: {0}% (うち消費電力の値がある {2}の使用電力量 約 {1})",
    ],
    ["{0} is now called {1}", "{0} 现在叫 {1}", "{0} se llama ahora {1}", "{0} heißt jetzt {1}", "{0} s'appelle maintenant {1}", "{0} の名前は {1} になりました"],
    ["updates are waiting", "有更新等待安装", "hay actualizaciones pendientes", "Updates stehen aus", "des mises à jour sont en attente", "インストール待ちの更新プログラムがあります"],
    [
        "{0}: updates have been waiting for {1}.",
        "{0}：更新已等待安装 {1}。",
        "{0}: hay actualizaciones pendientes desde hace {1}.",
        "{0}: Updates stehen seit {1} aus.",
        "{0} : des mises à jour sont en attente depuis {1}.",
        "{0}: 更新プログラムのインストール待ちが {1}続いています。",
    ],
    ["{0}: could not be checked for {1}", "{0}：有 {1}无法检查", "{0}: no se pudo comprobar durante {1}", "{0}: {1} lang nicht prüfbar", "{0} : vérification impossible pendant {1}", "{0}: 確認できず ({1})"],
    [
        "{0}: answered whenever it could be checked; could not be checked for {1}",
        "{0}：能检查时一直有响应；有 {1}无法检查",
        "{0}: respondió siempre que se pudo comprobar; no se pudo comprobar durante {1}",
        "{0}: hat bei jeder Prüfung geantwortet; {1} lang nicht prüfbar",
        "{0} : a répondu chaque fois que la vérification était possible ; vérification impossible pendant {1}",
        "{0}: 確認できた間はいつも応答あり、確認できず ({1})",
    ],
    ["    could not be checked for {0}", "    有 {0}无法检查", "    no se pudo comprobar durante {0}", "    {0} lang nicht prüfbar", "    vérification impossible pendant {0}", "    確認できず ({0})"],
    [
        "When the router or this computer's own network does not answer, nothing beyond it can be checked. That time is listed as \"could not be checked\".",
        "路由器或这台电脑自己的网络没有响应时，无法检查它后面的任何内容。这段时间列为“无法检查”。",
        "Cuando el router o la propia red de este equipo no responden, no se puede comprobar nada de lo que hay más allá. Ese tiempo aparece como \"no se pudo comprobar\".",
        "Wenn der Router oder das eigene Netzwerk dieses Computers nicht antwortet, kann nichts dahinter geprüft werden. Diese Zeit steht hier als „nicht prüfbar“.",
        "Quand le routeur ou le réseau de cet ordinateur ne répond pas, rien de ce qui est au-delà ne peut être vérifié. Ce temps est indiqué par « vérification impossible ».",
        "ルーターまたはこのコンピューター自身のネットワークが応答しない間は、その先にあるものを確認できません。その時間は「確認できず」と表示します。",
    ],
    [
        "Some readings are missing now.",
        "部分读数目前缺失。",
        "Ahora faltan algunas lecturas.",
        "Einige Messwerte fehlen zurzeit.",
        "Des mesures manquent en ce moment.",
        "現在、一部の測定値がありません。",
    ],
    [
        "Only the other computer can check what it watches. Time without a result from it is listed as \"could not be checked\".",
        "另一台电脑所监视的内容，只有那台电脑能检查。没有收到其结果的时间列为“无法检查”。",
        "Solo el otro equipo puede comprobar lo que vigila. El tiempo sin resultados suyos aparece como \"no se pudo comprobar\".",
        "Nur der andere Computer kann prüfen, was er überwacht. Zeit ohne Ergebnis von ihm steht hier als „nicht prüfbar“.",
        "Seul l'autre ordinateur peut vérifier ce qu'il surveille. Le temps sans résultat de sa part est indiqué par « vérification impossible ».",
        "ほかのコンピューターが監視しているものは、そのコンピューターだけが確認できます。結果が届かない時間は「確認できず」と表示します。",
    ],
    [
        "If a computer has not answered since the meters were started, that time is listed as \"could not be checked\".",
        "如果某台电脑自仪表启动以来一直没有响应，这段时间列为“无法检查”。",
        "Si un equipo no ha respondido desde que se iniciaron los medidores, ese tiempo aparece como \"no se pudo comprobar\".",
        "Wenn ein Computer seit dem Start der Anzeigen nicht geantwortet hat, steht diese Zeit hier als „nicht prüfbar“.",
        "Si un ordinateur n'a pas répondu depuis le démarrage des compteurs, ce temps est indiqué par « vérification impossible ».",
        "メーターの起動後に一度も応答していないコンピューターについては、その時間を「確認できず」と表示します。",
    ],
    [
        "{0} answers, but not with its readings ({1}). Type the address and port at which it shares its meters.",
        "{0} 有响应，但没有给出读数（{1}）。请输入它共享仪表时所用的地址和端口。",
        "{0} responde, pero no con sus lecturas ({1}). Escriba la dirección y el puerto en los que comparte sus medidores.",
        "{0} antwortet, aber nicht mit seinen Messwerten ({1}). Geben Sie die Adresse und den Port ein, unter denen er seine Anzeigen teilt.",
        "{0} répond, mais sans ses mesures ({1}). Saisissez l'adresse et le port auxquels il partage ses compteurs.",
        "{0} は応答しますが、測定値を返しません ({1})。そのコンピューターがメーターを共有しているアドレスとポートを入力してください。",
    ],
    [
        "The saved token cannot be read here. Please type it again.",
        "无法在这里读取已保存的令牌。请重新输入。",
        "El token guardado no se puede leer aquí. Escríbalo de nuevo.",
        "Das gespeicherte Token ist hier nicht lesbar. Bitte neu eingeben.",
        "Le jeton enregistré est illisible ici. Veuillez le saisir de nouveau.",
        "保存したトークンをここでは読み取れません。もう一度入力してください。",
    ],
    [
        "No alerts are sent to your phone, because the saved access token cannot be read on this computer. Please type it again under Phone in Settings.",
        "不会向你的手机发送提醒，因为无法在这台电脑上读取已保存的访问令牌。请在“设置”的“手机”中重新输入。",
        "No se envían alertas a su teléfono, porque el token de acceso guardado no se puede leer en este equipo. Escríbalo de nuevo en Teléfono, en Configuración.",
        "Es werden keine Hinweise an Ihr Handy gesendet, weil das gespeicherte Zugriffstoken auf diesem Computer nicht gelesen werden kann. Bitte geben Sie es in den Einstellungen unter „Handy“ neu ein.",
        "Aucune alerte n'est envoyée à votre téléphone, car le jeton d'accès enregistré ne peut pas être lu sur cet ordinateur. Veuillez le saisir de nouveau sous Téléphone, dans Paramètres.",
        "保存したアクセス トークンをこのコンピューターで読み取れないため、スマホに通知は送信されません。[設定] の [スマホ] でもう一度入力してください。",
    ],
    [
        "{0} answers, but with the page of another program. Type the address and port at which it shares its meters.",
        "{0} 有响应，但返回的是另一个程序的页面。请输入它共享仪表时所用的地址和端口。",
        "{0} responde, pero con la página de otro programa. Escriba la dirección y el puerto en los que comparte sus medidores.",
        "{0} antwortet, aber mit der Seite eines anderen Programms. Geben Sie die Adresse und den Port ein, unter denen er seine Anzeigen teilt.",
        "{0} répond, mais avec la page d'un autre programme. Saisissez l'adresse et le port auxquels il partage ses compteurs.",
        "{0} は応答しますが、別のプログラムのページを返します。そのコンピューターがメーターを共有しているアドレスとポートを入力してください。",
    ],
    // The service that shares before sign-in (early.rs). Not yet approved.
    [
        "Share at {0} even while nobody is signed in (Windows asks for approval)",
        "无人登录时也在 {0} 共享（Windows 会请求批准）",
        "Compartir en {0} también cuando nadie ha iniciado sesión (Windows pide permiso)",
        "Unter {0} auch teilen, wenn niemand angemeldet ist (Windows fragt nach Zustimmung)",
        "Partager à {0} même quand aucune session n'est ouverte (Windows demande votre accord)",
        "だれもサインインしていないときも {0} で共有 (Windows が承認を求めます)",
    ],
    [
        "Share at {0} even while nobody is signed in (older version: choose this line to remove it, and add it again)",
        "无人登录时也在 {0} 共享（版本较旧：选择此行可删除它，然后重新添加）",
        "Compartir en {0} también cuando nadie ha iniciado sesión (versión anterior: elija esta línea para quitarlo y añádalo de nuevo)",
        "Unter {0} auch teilen, wenn niemand angemeldet ist (ältere Version: mit dieser Zeile entfernen, dann neu hinzufügen)",
        "Partager à {0} même quand aucune session n'est ouverte (version plus ancienne : choisissez cette ligne pour supprimer le service, puis rajoutez-le)",
        "だれもサインインしていないときも {0} で共有 (古いバージョン: この行を選んで削除し、もう一度追加してください)",
    ],
    [
        "A service still shares this computer's readings at {0} (choose this line to remove it)",
        "有一个服务仍在 {0} 共享这台电脑的读数（选择此行可删除它）",
        "Un servicio sigue compartiendo las lecturas de este equipo en {0} (elija esta línea para quitarlo)",
        "Ein Dienst teilt die Messwerte dieses Computers noch unter {0} (diese Zeile wählen, um ihn zu entfernen)",
        "Un service partage encore les mesures de cet ordinateur à {0} (choisissez cette ligne pour le supprimer)",
        "サービスがまだ {0} でこのコンピューターの測定値を共有しています (この行を選ぶと削除できます)",
    ],
    [
        "Remove what is left of the service for the time when nobody is signed in (Windows asks for approval)",
        "删除服务残留：无人登录时使用的服务（Windows 会请求批准）",
        "Quitar lo que queda del servicio para cuando nadie ha iniciado sesión (Windows pide permiso)",
        "Reste des Dienstes entfernen, der teilt, wenn niemand angemeldet ist (Windows fragt nach Zustimmung)",
        "Supprimer ce qui reste du service pour les moments où aucune session n'est ouverte (Windows demande votre accord)",
        "サービスの残りを削除: だれもサインインしていないとき用 (Windows が承認を求めます)",
    ],
    [
        "Share these meters even while nobody is signed in? There is no password: anybody who can reach {0} can read them at any hour.\n\nYes: a small Windows service is added to this computer. A service is a program that runs in the background. After a restart, and whenever these meters are closed, this one shares the main readings at {0}. It shares the meters and the temperatures that you show now. If you later hide one of them, the service goes on sharing it until you remove the service and add it again. It does not share the power used, waiting updates, the health of the disks, the wear of the battery, the top speed or what you have watched. Windows will ask for your approval once.\n\nNo: nothing is added.",
        "无人登录时也共享这些仪表吗？没有密码：任何能访问 {0} 的人随时都能读取它们。\n\n是：在这台电脑上添加一个小型 Windows 服务。服务是在后台运行的程序。重启之后，以及每当这些仪表关闭时，这个服务会在 {0} 共享主要读数。它共享你现在显示的仪表和温度。如果你以后隐藏其中某一项，该服务仍会继续共享它，直到你删除该服务并重新添加。它不共享功耗、待安装的更新、磁盘健康状况、电池老化程度、最高网速以及你选择监视的内容。Windows 会请求你批准一次。\n\n否：不添加任何内容。",
        "¿Compartir estos medidores también cuando nadie ha iniciado sesión? No hay contraseña: cualquiera que pueda llegar a {0} puede leerlos a cualquier hora.\n\nSí: se añade a este equipo un pequeño servicio de Windows. Un servicio es un programa que funciona en segundo plano. Después de un reinicio, y siempre que estos medidores estén cerrados, este comparte las lecturas principales en {0}. Comparte los medidores y las temperaturas que usted muestra ahora. Si más tarde oculta alguno, el servicio lo sigue compartiendo hasta que usted quite el servicio y lo añada de nuevo. No comparte el consumo, las actualizaciones pendientes, el estado de los discos, el desgaste de la batería, la velocidad máxima ni lo que usted ha puesto a vigilar. Windows le pedirá permiso una vez.\n\nNo: no se añade nada.",
        "Diese Anzeigen auch teilen, wenn niemand angemeldet ist? Es gibt kein Kennwort: Jeder, der {0} erreichen kann, kann sie zu jeder Zeit lesen.\n\nJa: Auf diesem Computer wird ein kleiner Windows-Dienst hinzugefügt. Ein Dienst ist ein Programm, das im Hintergrund läuft. Nach einem Neustart und immer, wenn diese Anzeigen geschlossen sind, teilt dieser Dienst die wichtigsten Messwerte unter {0}. Er teilt die Anzeigen und die Temperaturen, die Sie jetzt zeigen. Wenn Sie später etwas davon ausblenden, teilt der Dienst es weiter, bis Sie ihn entfernen und neu hinzufügen. Er teilt nicht: Stromverbrauch, ausstehende Updates, Zustand der Datenträger, Verschleiß des Akkus, Höchstgeschwindigkeit und was Sie prüfen lassen. Windows fragt einmal nach Ihrer Zustimmung.\n\nNein: Es wird nichts hinzugefügt.",
        "Partager ces compteurs même quand aucune session n'est ouverte ? Il n'y a pas de mot de passe : toute personne qui peut atteindre {0} peut les lire à toute heure.\n\nOui : un petit service Windows est ajouté à cet ordinateur. Un service est un programme qui fonctionne en arrière-plan. Après un redémarrage, et chaque fois que ces compteurs sont fermés, celui-ci partage les mesures principales à {0}. Il partage les compteurs et les températures que vous affichez maintenant. Si vous en masquez un plus tard, le service continue de le partager jusqu'à ce que vous supprimiez le service et l'ajoutiez de nouveau. Il ne partage pas la consommation, les mises à jour en attente, l'état des disques, l'usure de la batterie, le débit maximal ni ce que vous faites surveiller. Windows demandera votre accord une fois.\n\nNon : rien n'est ajouté.",
        "だれもサインインしていないときも、このメーターを共有しますか? パスワードはありません。{0} に接続できる人はだれでも、いつでも読み取れます。\n\nはい: このコンピューターに小さな Windows サービスを追加します。サービスとは、バックグラウンドで動くプログラムです。このサービスは、再起動の後と、このメーターを閉じている間は、主な測定値を {0} で共有します。共有するのは、今表示しているメーターと温度です。後でどれかを非表示にしても、サービスを削除して追加し直すまでは、それも共有し続けます。消費電力、インストール待ちの更新、ディスクの状態、バッテリーの劣化、最高速度、監視を設定したものは共有しません。Windows が一度だけ承認を求めます。\n\nいいえ: 何も追加しません。",
    ],
    [
        "Remove the service that shares these meters while nobody is signed in?\n\nYes: the service, its program file and its firewall rule are removed. Windows will ask for your approval. After that, your other computers get no readings from this one while nobody is signed in.\n\nNo: the service stays as it is.",
        "要删除无人登录时共享这些仪表的服务吗？\n\n是：删除该服务、它的程序文件和它的防火墙规则。Windows 会请求你批准。此后，无人登录时，你的其他电脑得不到这台电脑的读数。\n\n否：该服务保持不变。",
        "¿Quitar el servicio que comparte estos medidores cuando nadie ha iniciado sesión?\n\nSí: se quitan el servicio, su archivo de programa y su regla del firewall. Windows le pedirá permiso. Después, sus otros equipos no reciben lecturas de este mientras nadie haya iniciado sesión.\n\nNo: el servicio se queda como está.",
        "Den Dienst entfernen, der diese Anzeigen teilt, wenn niemand angemeldet ist?\n\nJa: Der Dienst, seine Programmdatei und seine Firewallregel werden entfernt. Windows fragt nach Ihrer Zustimmung. Danach bekommen Ihre anderen Computer keine Messwerte von diesem, solange niemand angemeldet ist.\n\nNein: Der Dienst bleibt, wie er ist.",
        "Supprimer le service qui partage ces compteurs quand aucune session n'est ouverte ?\n\nOui : le service, son fichier de programme et sa règle de pare-feu sont supprimés. Windows demandera votre accord. Ensuite, vos autres ordinateurs ne reçoivent plus de mesures de celui-ci quand aucune session n'est ouverte.\n\nNon : le service reste tel quel.",
        "だれもサインインしていないときにこのメーターを共有するサービスを削除しますか?\n\nはい: サービス、そのプログラム ファイル、ファイアウォールの規則を削除します。Windows が承認を求めます。その後は、だれもサインインしていない間、ほかのコンピューターはこのコンピューターの測定値を受け取れません。\n\nいいえ: サービスはそのまま残ります。",
    ],
    [
        "The service that shares these meters while nobody is signed in still uses {0}. Do you want to move it to {1}?\n\nYes: it shares them only at {1}. Windows will ask for your approval.\n\nNo: the service stays at {0}. It then shares them there at any hour, also while you are signed in. You can remove it in the meters' menu.",
        "无人登录时共享这些仪表的服务仍在使用 {0}。要将它移到 {1} 吗？\n\n是：它只在 {1} 共享仪表。Windows 会请求你批准。\n\n否：该服务留在 {0}。此后它随时都在那里共享仪表，你登录时也是如此。你可以在仪表的菜单中删除它。",
        "El servicio que comparte estos medidores cuando nadie ha iniciado sesión todavía usa {0}. ¿Desea pasarlo a {1}?\n\nSí: los comparte solo en {1}. Windows le pedirá permiso.\n\nNo: el servicio se queda en {0}. Entonces los comparte allí a cualquier hora, también mientras usted tiene la sesión iniciada. Puede quitarlo en el menú de los medidores.",
        "Der Dienst, der diese Anzeigen teilt, wenn niemand angemeldet ist, verwendet noch {0}. Möchten Sie ihn auf {1} umstellen?\n\nJa: Er teilt sie nur noch unter {1}. Windows fragt nach Ihrer Zustimmung.\n\nNein: Der Dienst bleibt bei {0}. Er teilt sie dort dann zu jeder Zeit, auch während Sie angemeldet sind. Sie können ihn im Menü der Anzeigen entfernen.",
        "Le service qui partage ces compteurs quand aucune session n'est ouverte utilise encore {0}. Voulez-vous le déplacer vers {1} ?\n\nOui : il les partage seulement à {1}. Windows demandera votre accord.\n\nNon : le service reste à {0}. Il y partage alors les compteurs à toute heure, même pendant que votre session est ouverte. Vous pouvez le supprimer dans le menu des compteurs.",
        "だれもサインインしていないときにこのメーターを共有するサービスは、まだ {0} を使っています。{1} に移しますか?\n\nはい: {1} だけで共有します。Windows が承認を求めます。\n\nいいえ: サービスは {0} のままです。その場合、サインイン中も含めて、いつでもそこで共有します。メーターのメニューで削除できます。",
    ],
    [
        "You have stopped sharing these meters with other computers. But the service that you added for the time when nobody is signed in still shares them at {0}. It runs in the background, apart from the meters. Do you want to remove that service too?\n\nYes: the service, its program file and its firewall rule are removed, and nothing is shared any more. Windows will ask for your approval.\n\nNo: the service stays. It then shares them at {0} at any hour, also while you are signed in. You can remove it later in the meters' menu.",
        "你已停止与其他电脑共享这些仪表。但是，你为无人登录时添加的服务仍在 {0} 共享它们。它在后台运行，与仪表分开。要把该服务也删除吗？\n\n是：删除该服务、它的程序文件和它的防火墙规则，不再共享任何内容。Windows 会请求你批准。\n\n否：保留该服务。此后它随时都在 {0} 共享仪表，你登录时也是如此。你以后可以在仪表的菜单中删除它。",
        "Usted ha dejado de compartir estos medidores con otros equipos. Pero el servicio que añadió para cuando nadie ha iniciado sesión todavía los comparte en {0}. Funciona en segundo plano, aparte de los medidores. ¿Desea quitar también ese servicio?\n\nSí: se quitan el servicio, su archivo de programa y su regla del firewall, y ya no se comparte nada. Windows le pedirá permiso.\n\nNo: el servicio se queda. Entonces los comparte en {0} a cualquier hora, también mientras usted tiene la sesión iniciada. Puede quitarlo más tarde en el menú de los medidores.",
        "Sie teilen diese Anzeigen nicht mehr mit anderen Computern. Aber der Dienst, den Sie für die Zeit hinzugefügt haben, in der niemand angemeldet ist, teilt sie noch unter {0}. Er läuft im Hintergrund, getrennt von den Anzeigen. Möchten Sie auch diesen Dienst entfernen?\n\nJa: Der Dienst, seine Programmdatei und seine Firewallregel werden entfernt, und es wird nichts mehr geteilt. Windows fragt nach Ihrer Zustimmung.\n\nNein: Der Dienst bleibt. Er teilt sie unter {0} dann zu jeder Zeit, auch während Sie angemeldet sind. Sie können ihn später im Menü der Anzeigen entfernen.",
        "Vous avez arrêté de partager ces compteurs avec d'autres ordinateurs. Mais le service que vous avez ajouté pour les moments où aucune session n'est ouverte les partage encore à {0}. Il fonctionne en arrière-plan, séparément des compteurs. Voulez-vous supprimer aussi ce service ?\n\nOui : le service, son fichier de programme et sa règle de pare-feu sont supprimés, et plus rien n'est partagé. Windows demandera votre accord.\n\nNon : le service reste. Il partage alors les compteurs à {0} à toute heure, même pendant que votre session est ouverte. Vous pouvez le supprimer plus tard dans le menu des compteurs.",
        "このメーターをほかのコンピューターと共有するのをやめました。ただし、だれもサインインしていないとき用に追加したサービスは、まだ {0} で共有しています。このサービスは、メーターとは別にバックグラウンドで動いています。このサービスも削除しますか?\n\nはい: サービス、そのプログラム ファイル、ファイアウォールの規則を削除し、何も共有しなくなります。Windows が承認を求めます。\n\nいいえ: サービスは残ります。その場合、サインイン中も含めて、いつでも {0} で共有します。後でメーターのメニューから削除できます。",
    ],
    [
        "The service that shares these meters while nobody is signed in is still version {0}. Do you want to update it to version {1}?\n\nYes: it is updated and goes on sharing at {2}. Windows will ask for your approval.\n\nNo: version {0} stays and goes on sharing. The meters' menu says that it is older. To update it later:\n1. Remove it there.\n2. Add it again.",
        "无人登录时共享这些仪表的服务仍是版本 {0}。要将它更新到版本 {1} 吗？\n\n是：更新该服务，它继续在 {2} 共享。Windows 会请求你批准。\n\n否：保留版本 {0}，它继续共享。仪表的菜单会注明它的版本较旧。以后要更新时：\n1. 在菜单中删除它。\n2. 重新添加它。",
        "El servicio que comparte estos medidores cuando nadie ha iniciado sesión todavía es la versión {0}. ¿Desea actualizarlo a la versión {1}?\n\nSí: se actualiza y sigue compartiendo en {2}. Windows le pedirá permiso.\n\nNo: la versión {0} se queda y sigue compartiendo. El menú de los medidores indica que es anterior. Para actualizarlo más tarde:\n1. Quítelo allí.\n2. Añádalo de nuevo.",
        "Der Dienst, der diese Anzeigen teilt, wenn niemand angemeldet ist, hat noch Version {0}. Möchten Sie ihn auf Version {1} aktualisieren?\n\nJa: Er wird aktualisiert und teilt weiter unter {2}. Windows fragt nach Ihrer Zustimmung.\n\nNein: Version {0} bleibt und teilt weiter. Das Menü der Anzeigen sagt, dass sie älter ist. So aktualisieren Sie den Dienst später:\n1. Entfernen Sie ihn dort.\n2. Fügen Sie ihn neu hinzu.",
        "Le service qui partage ces compteurs quand aucune session n'est ouverte est encore en version {0}. Voulez-vous le mettre à jour vers la version {1} ?\n\nOui : il est mis à jour et continue de partager à {2}. Windows demandera votre accord.\n\nNon : la version {0} reste et continue de partager. Le menu des compteurs indique qu'elle est plus ancienne. Pour mettre le service à jour plus tard :\n1. Supprimez-le dans ce menu.\n2. Ajoutez-le de nouveau.",
        "だれもサインインしていないときにこのメーターを共有するサービスは、まだバージョン {0} です。バージョン {1} に更新しますか?\n\nはい: 更新して、引き続き {2} で共有します。Windows が承認を求めます。\n\nいいえ: バージョン {0} が残り、共有を続けます。メーターのメニューに、古いバージョンであることが表示されます。後で更新するには:\n1. メニューでサービスを削除します。\n2. もう一度追加します。",
    ],
    [
        "The service is added. It answers at {0} whenever nobody is signed in or these meters are closed.\n\nTo remove it, choose the same line in the menu again.",
        "已添加该服务。无人登录或这些仪表关闭时，它会在 {0} 响应。\n\n要删除它，请再次选择菜单中的同一行。",
        "Se añadió el servicio. Responde en {0} siempre que nadie haya iniciado sesión o estos medidores estén cerrados.\n\nPara quitarlo, elija de nuevo la misma línea del menú.",
        "Der Dienst wurde hinzugefügt. Er antwortet unter {0}, wenn niemand angemeldet ist oder diese Anzeigen geschlossen sind.\n\nUm ihn zu entfernen, wählen Sie dieselbe Zeile im Menü noch einmal.",
        "Le service est ajouté. Il répond à {0} quand aucune session n'est ouverte ou que ces compteurs sont fermés.\n\nPour le supprimer, choisissez de nouveau la même ligne du menu.",
        "サービスを追加しました。だれもサインインしていないとき、またはこのメーターを閉じている間、{0} で応答します。\n\n削除するには、メニューの同じ行をもう一度選んでください。",
    ],
    [
        "The service now answers at {0} whenever nobody is signed in or these meters are closed.",
        "无人登录或这些仪表关闭时，该服务现在会在 {0} 响应。",
        "El servicio responde ahora en {0} siempre que nadie haya iniciado sesión o estos medidores estén cerrados.",
        "Der Dienst antwortet jetzt unter {0}, wenn niemand angemeldet ist oder diese Anzeigen geschlossen sind.",
        "Le service répond maintenant à {0} quand aucune session n'est ouverte ou que ces compteurs sont fermés.",
        "サービスは今後、だれもサインインしていないとき、またはこのメーターを閉じている間、{0} で応答します。",
    ],
    [
        "The service, its program file and its firewall rule are removed.",
        "已删除该服务、它的程序文件和防火墙规则。",
        "Se quitaron el servicio, su archivo de programa y su regla del firewall.",
        "Der Dienst, seine Programmdatei und seine Firewallregel wurden entfernt.",
        "Le service, son fichier de programme et sa règle de pare-feu sont supprimés.",
        "サービス、そのプログラム ファイル、ファイアウォールの規則を削除しました。",
    ],
    [
        "The service that shares these meters while nobody is signed in was not removed. Do you want to remove the meters without it?\n\nYes: the meters are removed and the service stays. It goes on sharing this computer's readings with anybody who can reach its address.\n\nNo: nothing more is removed, and you can try again.",
        "无人登录时共享这些仪表的服务没有被删除。要在不删除它的情况下卸载仪表吗？\n\n是：卸载仪表，保留该服务。它继续与任何能访问其地址的人共享这台电脑的读数。\n\n否：不再删除其他内容，你可以重试。",
        "El servicio que comparte estos medidores cuando nadie ha iniciado sesión no se quitó. ¿Desea quitar los medidores sin él?\n\nSí: se quitan los medidores y el servicio se queda. Sigue compartiendo las lecturas de este equipo con cualquiera que pueda llegar a su dirección.\n\nNo: no se quita nada más y puede intentarlo de nuevo.",
        "Der Dienst, der diese Anzeigen teilt, wenn niemand angemeldet ist, wurde nicht entfernt. Möchten Sie die Anzeigen ohne ihn entfernen?\n\nJa: Die Anzeigen werden entfernt, und der Dienst bleibt. Er teilt die Messwerte dieses Computers weiter mit allen, die seine Adresse erreichen können.\n\nNein: Es wird nichts weiter entfernt, und Sie können es erneut versuchen.",
        "Le service qui partage ces compteurs quand aucune session n'est ouverte n'a pas été supprimé. Voulez-vous désinstaller les compteurs sans lui ?\n\nOui : les compteurs sont désinstallés et le service reste. Il continue de partager les mesures de cet ordinateur avec toute personne qui peut atteindre son adresse.\n\nNon : rien de plus n'est supprimé, et vous pouvez réessayer.",
        "だれもサインインしていないときにこのメーターを共有するサービスは削除されませんでした。サービスを残したままメーターを削除しますか?\n\nはい: メーターは削除され、サービスは残ります。サービスは、そのアドレスに接続できる人すべてと、このコンピューターの測定値を共有し続けます。\n\nいいえ: これ以上は何も削除されません。もう一度お試しいただけます。",
    ],
    [
        "Two services were not removed: the CPU temperature service, and the service that shares these meters while nobody is signed in. Do you want to remove the meters without them?\n\nYes: the meters are removed and both services stay. The CPU temperature service serves everyone who uses this computer. The other one goes on sharing this computer's readings with anybody who can reach its address.\n\nNo: nothing is removed, and you can try again.",
        "两个服务没有被删除：CPU 温度服务，以及无人登录时共享这些仪表的服务。要在不删除它们的情况下卸载仪表吗？\n\n是：卸载仪表，保留两个服务。CPU 温度服务为使用这台电脑的所有人服务。另一个服务继续与任何能访问其地址的人共享这台电脑的读数。\n\n否：不卸载也不删除任何内容，你可以重试。",
        "No se quitaron dos servicios: el servicio de temperatura de la CPU y el servicio que comparte estos medidores cuando nadie ha iniciado sesión. ¿Desea quitar los medidores sin ellos?\n\nSí: se quitan los medidores y los dos servicios se quedan. El servicio de temperatura de la CPU sirve a todas las personas que usan este equipo. El otro sigue compartiendo las lecturas de este equipo con cualquiera que pueda llegar a su dirección.\n\nNo: no se quita nada y puede intentarlo de nuevo.",
        "Zwei Dienste wurden nicht entfernt: der CPU-Temperaturdienst und der Dienst, der diese Anzeigen teilt, wenn niemand angemeldet ist. Möchten Sie die Anzeigen ohne sie entfernen?\n\nJa: Die Anzeigen werden entfernt, und beide Dienste bleiben. Der CPU-Temperaturdienst dient allen, die diesen Computer nutzen. Der andere teilt die Messwerte dieses Computers weiter mit allen, die seine Adresse erreichen können.\n\nNein: Es wird nichts entfernt, und Sie können es erneut versuchen.",
        "Deux services n'ont pas été supprimés : le service de température du processeur, et le service qui partage ces compteurs quand aucune session n'est ouverte. Voulez-vous désinstaller les compteurs sans eux ?\n\nOui : les compteurs sont désinstallés et les deux services restent. Le service de température du processeur sert à toutes les personnes qui utilisent cet ordinateur. L'autre continue de partager les mesures de cet ordinateur avec toute personne qui peut atteindre son adresse.\n\nNon : rien n'est supprimé, et vous pouvez réessayer.",
        "2 つのサービスが削除されませんでした。CPU 温度サービスと、だれもサインインしていないときにこのメーターを共有するサービスです。これらを残したままメーターを削除しますか?\n\nはい: メーターは削除され、両方のサービスは残ります。CPU 温度サービスは、このコンピューターを使う全員のためのものです。もう 1 つのサービスは、そのアドレスに接続できる人すべてと、このコンピューターの測定値を共有し続けます。\n\nいいえ: 何も削除されません。もう一度お試しいただけます。",
    ],
    [
        "The service could not be added, and nothing of it is left on this computer.",
        "无法添加该服务，这台电脑上没有留下它的任何内容。",
        "No se pudo añadir el servicio, y no queda nada de él en este equipo.",
        "Der Dienst konnte nicht hinzugefügt werden, und auf diesem Computer ist nichts von ihm geblieben.",
        "Le service n'a pas pu être ajouté, et il n'en reste rien sur cet ordinateur.",
        "サービスを追加できませんでした。このコンピューターには、このサービスのものは何も残っていません。",
    ],
    [
        "The service could not be removed completely.\n\n1. Restart Windows.\n2. Right-click the meters.\n3. Choose the line about this service.",
        "无法完全删除该服务。\n\n1. 重启 Windows。\n2. 右键单击仪表。\n3. 选择关于此服务的那一行。",
        "No se pudo quitar el servicio por completo.\n\n1. Reinicie Windows.\n2. Haga clic con el botón derecho en los medidores.\n3. Elija la línea sobre este servicio.",
        "Der Dienst konnte nicht vollständig entfernt werden.\n\n1. Starten Sie Windows neu.\n2. Klicken Sie mit der rechten Maustaste auf die Anzeigen.\n3. Wählen Sie die Zeile zu diesem Dienst.",
        "Le service n'a pas pu être supprimé complètement.\n\n1. Redémarrez Windows.\n2. Faites un clic droit sur les compteurs.\n3. Choisissez la ligne qui concerne ce service.",
        "サービスを完全には削除できませんでした。\n\n1. Windows を再起動します。\n2. メーターを右クリックします。\n3. このサービスの行を選びます。",
    ],
    // End of the words for the service before sign-in.
    [
        "Share at {0} even while nobody is signed in (shares more than you show now: choose this line to remove it, and add it again)",
        "无人登录时也在 {0} 共享（共享的内容比你现在显示的多：选择此行可删除它，然后重新添加）",
        "Compartir en {0} también cuando nadie ha iniciado sesión (comparte más de lo que muestra ahora: elija esta línea para quitarlo y añádalo de nuevo)",
        "Unter {0} auch teilen, wenn niemand angemeldet ist (teilt mehr, als Sie jetzt zeigen: mit dieser Zeile entfernen, dann neu hinzufügen)",
        "Partager à {0} même quand aucune session n'est ouverte (partage plus que ce que vous affichez : choisissez cette ligne pour supprimer le service, puis rajoutez-le)",
        "だれもサインインしていないときも {0} で共有 (今の表示より多く共有しています: この行を選んで削除し、もう一度追加してください)",
    ],
    [
        "Share at {0} even while nobody is signed in (older version, and shares more than you show now: choose this line to remove it, and add it again)",
        "无人登录时也在 {0} 共享（版本较旧，而且共享的内容比你现在显示的多：选择此行可删除它，然后重新添加）",
        "Compartir en {0} también cuando nadie ha iniciado sesión (versión anterior, y comparte más de lo que muestra ahora: elija esta línea para quitarlo y añádalo de nuevo)",
        "Unter {0} auch teilen, wenn niemand angemeldet ist (ältere Version, teilt mehr, als Sie jetzt zeigen: mit dieser Zeile entfernen, dann neu hinzufügen)",
        "Partager à {0} même quand aucune session n'est ouverte (plus ancien, et partage plus que ce que vous affichez : choisissez cette ligne pour supprimer le service, puis rajoutez-le)",
        "だれもサインインしていないときも {0} で共有 (古いバージョンで、今の表示より多く共有しています: この行を選んで削除し、もう一度追加してください)",
    ],
    [
        "An older service still shares this computer's readings at {0} (choose this line to remove it)",
        "有一个旧版本的服务仍在 {0} 共享这台电脑的读数（选择此行可删除它）",
        "Un servicio de una versión anterior sigue compartiendo las lecturas de este equipo en {0} (elija esta línea para quitarlo)",
        "Ein älterer Dienst teilt die Messwerte dieses Computers noch unter {0} (diese Zeile wählen, um ihn zu entfernen)",
        "Un service plus ancien partage encore les mesures de cet ordinateur à {0} (choisissez cette ligne pour le supprimer)",
        "古いバージョンのサービスがまだ {0} でこのコンピューターの測定値を共有しています (この行を選ぶと削除できます)",
    ],
    [
        "A service from the download shares this computer's readings at {0} (choose this line to read how to remove it)",
        "下载版添加的服务在 {0} 共享这台电脑的读数（选择此行可查看如何删除它）",
        "Un servicio de la versión descargada comparte las lecturas de este equipo en {0} (elija esta línea para leer cómo quitarlo)",
        "Ein Dienst der Download-Version teilt die Messwerte dieses Computers unter {0} (diese Zeile wählen, um zu lesen, wie man ihn entfernt)",
        "Un service de la version téléchargée partage les mesures de cet ordinateur à {0} (choisissez cette ligne pour lire comment le supprimer)",
        "ダウンロード版のサービスが {0} でこのコンピューターの測定値を共有しています (この行を選ぶと削除の方法を読めます)",
    ],
    [
        "The service that shares these meters while nobody is signed in still uses {0}. This computer does not have the address {2} at the moment. Do you want to move the service to {1} anyway?\n\nYes: it stops sharing them at {0}. It shares them at {1} once this computer has that address, for example after a VPN connects. Windows will ask for your approval.\n\nNo: the service stays at {0}. It then shares them there at any hour, also while you are signed in. You can remove it in the meters' menu.",
        "无人登录时共享这些仪表的服务仍在使用 {0}。这台电脑目前没有地址 {2}。仍要将该服务移到 {1} 吗？\n\n是：它不再在 {0} 共享仪表。这台电脑有了该地址后，例如在 VPN 连接后，它就在 {1} 共享。Windows 会请求你批准。\n\n否：该服务留在 {0}。此后它随时都在那里共享仪表，你登录时也是如此。你可以在仪表的菜单中删除它。",
        "El servicio que comparte estos medidores cuando nadie ha iniciado sesión todavía usa {0}. Este equipo no tiene la dirección {2} en este momento. ¿Desea pasar el servicio a {1} de todos modos?\n\nSí: deja de compartirlos en {0}. Los comparte en {1} en cuanto este equipo tenga esa dirección, por ejemplo después de que se conecte una VPN. Windows le pedirá permiso.\n\nNo: el servicio se queda en {0}. Entonces los comparte allí a cualquier hora, también mientras usted tiene la sesión iniciada. Puede quitarlo en el menú de los medidores.",
        "Der Dienst, der diese Anzeigen teilt, wenn niemand angemeldet ist, verwendet noch {0}. Dieser Computer hat die Adresse {2} im Moment nicht. Möchten Sie den Dienst trotzdem auf {1} umstellen?\n\nJa: Er teilt sie nicht mehr unter {0}. Er teilt sie unter {1}, sobald dieser Computer diese Adresse hat, zum Beispiel wenn sich ein VPN verbunden hat. Windows fragt nach Ihrer Zustimmung.\n\nNein: Der Dienst bleibt bei {0}. Er teilt sie dort dann zu jeder Zeit, auch während Sie angemeldet sind. Sie können ihn im Menü der Anzeigen entfernen.",
        "Le service qui partage ces compteurs quand aucune session n'est ouverte utilise encore {0}. Cet ordinateur n'a pas l'adresse {2} en ce moment. Voulez-vous quand même déplacer le service vers {1} ?\n\nOui : il ne les partage plus à {0}. Il les partage à {1} dès que cet ordinateur a cette adresse, par exemple après la connexion d'un VPN. Windows demandera votre accord.\n\nNon : le service reste à {0}. Il y partage alors les compteurs à toute heure, même pendant que votre session est ouverte. Vous pouvez le supprimer dans le menu des compteurs.",
        "だれもサインインしていないときにこのメーターを共有するサービスは、まだ {0} を使っています。このコンピューターには現在、アドレス {2} がありません。それでもサービスを {1} に移しますか?\n\nはい: {0} では共有しなくなります。VPN に接続した後など、このコンピューターがそのアドレスを持つようになると、{1} で共有します。Windows が承認を求めます。\n\nいいえ: サービスは {0} のままです。その場合、サインイン中も含めて、いつでもそこで共有します。メーターのメニューで削除できます。",
    ],
    [
        "The service is changed, but this computer does not have the address {0} at the moment. Once it does, the service answers there whenever nobody is signed in or these meters are closed.",
        "已更改该服务，但这台电脑目前没有地址 {0}。有了该地址后，无人登录或这些仪表关闭时，该服务会在那里响应。",
        "Se cambió el servicio, pero este equipo no tiene la dirección {0} en este momento. En cuanto la tenga, el servicio responde allí siempre que nadie haya iniciado sesión o estos medidores estén cerrados.",
        "Der Dienst wurde geändert, aber dieser Computer hat die Adresse {0} im Moment nicht. Sobald er sie hat, antwortet der Dienst dort immer, wenn niemand angemeldet ist oder diese Anzeigen geschlossen sind.",
        "Le service est modifié, mais cet ordinateur n'a pas l'adresse {0} en ce moment. Dès qu'il l'aura, le service y répondra quand aucune session n'est ouverte ou que ces compteurs sont fermés.",
        "サービスを変更しましたが、このコンピューターには現在、アドレス {0} がありません。そのアドレスを持つようになると、サービスは、だれもサインインしていないとき、またはこのメーターを閉じている間、そこで応答します。",
    ],
    [
        "The service stays as it was, because the approval was not given. It still shares these meters at {0}. It now does so at any hour, also while you are signed in. You can remove it in the meters' menu.",
        "没有得到批准，因此该服务保持不变。它仍在 {0} 共享这些仪表，而且现在随时都会共享，你登录时也是如此。你可以在仪表的菜单中删除它。",
        "El servicio se queda como estaba, porque no se dio el permiso. Todavía comparte estos medidores en {0}. Ahora lo hace a cualquier hora, también mientras usted tiene la sesión iniciada. Puede quitarlo en el menú de los medidores.",
        "Der Dienst bleibt, wie er war, weil die Zustimmung nicht gegeben wurde. Er teilt diese Anzeigen weiter unter {0}. Er tut das jetzt zu jeder Zeit, auch während Sie angemeldet sind. Sie können ihn im Menü der Anzeigen entfernen.",
        "Le service reste tel qu'il était, car l'accord n'a pas été donné. Il partage encore ces compteurs à {0}. Il le fait maintenant à toute heure, même pendant que votre session est ouverte. Vous pouvez le supprimer dans le menu des compteurs.",
        "承認されなかったため、サービスは元のままです。引き続き {0} でこのメーターを共有します。今後はサインイン中も含めて、いつでも共有します。メーターのメニューで削除できます。",
    ],
    [
        "The service that shared these meters while nobody is signed in is removed, so it no longer shares anything. Its program file is still on this computer, and perhaps its firewall rule too. These two parts share nothing. Do you want to remove the meters anyway?\n\nYes: the meters are removed and these parts stay. How to remove them by hand is at github.com/GeodeForge/taskbar-system-hud, under \"While nobody is signed in\".\n\nNo: nothing more is removed, and you can try again.",
        "无人登录时共享这些仪表的服务已删除，因此不再共享任何内容。它的程序文件仍在这台电脑上，可能还有它的防火墙规则。这两个部分不共享任何内容。仍要卸载仪表吗？\n\n是：卸载仪表，保留这些部分。手动删除它们的方法见 github.com/GeodeForge/taskbar-system-hud 的“While nobody is signed in”部分。\n\n否：不再删除其他内容，你可以重试。",
        "Se quitó el servicio que compartía estos medidores cuando nadie había iniciado sesión, así que ya no comparte nada. Su archivo de programa sigue en este equipo, y quizá también su regla del firewall. Estas dos partes no comparten nada. ¿Desea quitar los medidores de todos modos?\n\nSí: se quitan los medidores y estas partes se quedan. En github.com/GeodeForge/taskbar-system-hud, en \"While nobody is signed in\", se explica cómo quitarlas a mano.\n\nNo: no se quita nada más y puede intentarlo de nuevo.",
        "Der Dienst, der diese Anzeigen teilte, wenn niemand angemeldet ist, wurde entfernt und teilt daher nichts mehr. Seine Programmdatei ist noch auf diesem Computer, vielleicht auch seine Firewallregel. Diese beiden Teile teilen nichts. Möchten Sie die Anzeigen trotzdem entfernen?\n\nJa: Die Anzeigen werden entfernt, und diese Teile bleiben. Wie Sie sie von Hand entfernen, steht auf github.com/GeodeForge/taskbar-system-hud unter „While nobody is signed in“.\n\nNein: Es wird nichts weiter entfernt, und Sie können es erneut versuchen.",
        "Le service qui partageait ces compteurs quand aucune session n'est ouverte est supprimé. Il ne partage donc plus rien. Son fichier de programme est encore sur cet ordinateur, et peut-être aussi sa règle de pare-feu. Ces deux éléments ne partagent rien. Voulez-vous quand même désinstaller les compteurs ?\n\nOui : les compteurs sont désinstallés et ces éléments restent. Pour savoir comment les supprimer à la main, consultez github.com/GeodeForge/taskbar-system-hud, sous « While nobody is signed in ».\n\nNon : rien de plus n'est supprimé, et vous pouvez réessayer.",
        "だれもサインインしていないときにこのメーターを共有していたサービスは削除されたため、もう何も共有しません。ただし、そのプログラム ファイルはまだこのコンピューターにあり、ファイアウォールの規則も残っている可能性があります。この 2 つは何も共有しません。それでもメーターを削除しますか?\n\nはい: メーターは削除され、この 2 つは残ります。手動で削除する方法は、github.com/GeodeForge/taskbar-system-hud の \"While nobody is signed in\" にあります。\n\nいいえ: これ以上は何も削除されません。もう一度お試しいただけます。",
    ],
    [
        "A service stays on this computer when your meters are removed. Another person who uses this computer added it. It shares this computer's readings at {0}, even while nobody is signed in. That person can remove it in the menu of their meters. An administrator can remove it by hand. How to do that is at github.com/GeodeForge/taskbar-system-hud, under \"While nobody is signed in\".",
        "卸载你的仪表后，有一个服务会留在这台电脑上。它是由使用这台电脑的另一个人添加的。它在 {0} 共享这台电脑的读数，即使无人登录时也是如此。那个人可以在自己仪表的菜单中删除它。管理员可以手动删除它，方法见 github.com/GeodeForge/taskbar-system-hud 的“While nobody is signed in”部分。",
        "Un servicio se queda en este equipo cuando se quitan los medidores de usted. Lo añadió otra persona que usa este equipo. Comparte las lecturas de este equipo en {0}, incluso cuando nadie ha iniciado sesión. Esa persona puede quitarlo en el menú de sus medidores. Un administrador puede quitarlo a mano. En github.com/GeodeForge/taskbar-system-hud, en \"While nobody is signed in\", se explica cómo hacerlo.",
        "Ein Dienst bleibt auf diesem Computer, wenn Ihre Anzeigen entfernt werden. Eine andere Person, die diesen Computer nutzt, hat ihn hinzugefügt. Er teilt die Messwerte dieses Computers unter {0}, auch wenn niemand angemeldet ist. Diese Person kann ihn im Menü ihrer Anzeigen entfernen. Ein Administrator kann ihn von Hand entfernen. Wie das geht, steht auf github.com/GeodeForge/taskbar-system-hud unter „While nobody is signed in“.",
        "Un service reste sur cet ordinateur quand vos compteurs sont désinstallés. Une autre personne qui utilise cet ordinateur l'a ajouté. Il partage les mesures de cet ordinateur à {0}, même quand aucune session n'est ouverte. Cette personne peut le supprimer dans le menu de ses compteurs. Un administrateur peut le supprimer à la main. Pour savoir comment, consultez github.com/GeodeForge/taskbar-system-hud, sous « While nobody is signed in ».",
        "あなたのメーターを削除しても、サービスが 1 つこのコンピューターに残ります。このコンピューターを使う別の人が追加したものです。だれもサインインしていないときも含めて、このコンピューターの測定値を {0} で共有します。追加した人は、自分のメーターのメニューで削除できます。管理者は手動で削除できます。その方法は、github.com/GeodeForge/taskbar-system-hud の \"While nobody is signed in\" にあります。",
    ],
    [
        "Nothing was changed, because the Windows service \"{0}\" is not running. The service that shares your meters needs a rule in Windows' firewall, and Windows cannot make that rule now.\n\n1. Restart Windows.\n2. Try again.\n\nIf that does not help, \"{0}\" may be disabled on this computer. An administrator then has to enable it first.",
        "没有做任何更改，因为 Windows 服务“{0}”未运行。共享仪表的服务需要一条 Windows 防火墙规则，而 Windows 现在无法创建该规则。\n\n1. 重启 Windows。\n2. 重试。\n\n如果仍然不行，“{0}”可能在这台电脑上已被禁用。管理员必须先将它启用。",
        "No se cambió nada, porque el servicio de Windows \"{0}\" no está en ejecución. El servicio que comparte sus medidores necesita una regla en el firewall de Windows, y Windows no puede crear esa regla ahora.\n\n1. Reinicie Windows.\n2. Inténtelo de nuevo.\n\nSi eso no ayuda, puede que \"{0}\" esté deshabilitado en este equipo. En ese caso, primero tiene que habilitarlo un administrador.",
        "Es wurde nichts geändert, weil der Windows-Dienst „{0}“ nicht läuft. Der Dienst, der Ihre Anzeigen teilt, braucht eine Regel in der Windows-Firewall, und Windows kann diese Regel jetzt nicht anlegen.\n\n1. Starten Sie Windows neu.\n2. Versuchen Sie es erneut.\n\nWenn das nicht hilft, ist „{0}“ auf diesem Computer vielleicht deaktiviert. Dann muss ein Administrator den Dienst zuerst aktivieren.",
        "Rien n'a été modifié, car le service Windows « {0} » n'est pas en cours d'exécution. Le service qui partage vos compteurs a besoin d'une règle dans le pare-feu de Windows, et Windows ne peut pas créer cette règle maintenant.\n\n1. Redémarrez Windows.\n2. Réessayez.\n\nSi cela n'aide pas, « {0} » est peut-être désactivé sur cet ordinateur. Un administrateur doit alors d'abord l'activer.",
        "Windows サービス「{0}」が実行されていないため、何も変更しませんでした。メーターを共有するサービスには Windows のファイアウォールの規則が必要ですが、今は Windows がその規則を作成できません。\n\n1. Windows を再起動します。\n2. もう一度試します。\n\nそれでもうまくいかない場合は、このコンピューターで「{0}」が無効になっている可能性があります。その場合は、先に管理者が有効にする必要があります。",
    ],
    [
        "The service is removed and no longer shares anything. Its firewall rule and its program file are still on this computer, because the Windows service \"{0}\" is not running.\n\n1. Restart Windows.\n2. Right-click the meters.\n3. Choose the line that begins with \"Remove what is left of the service\".\n\nIf that does not help, \"{0}\" may be disabled on this computer. An administrator then has to enable it first.",
        "该服务已删除，不再共享任何内容。它的防火墙规则和程序文件仍在这台电脑上，因为 Windows 服务“{0}”未运行。\n\n1. 重启 Windows。\n2. 右键单击仪表。\n3. 选择以“删除服务残留”开头的那一行。\n\n如果仍然不行，“{0}”可能在这台电脑上已被禁用。管理员必须先将它启用。",
        "Se quitó el servicio y ya no comparte nada. Su regla del firewall y su archivo de programa siguen en este equipo, porque el servicio de Windows \"{0}\" no está en ejecución.\n\n1. Reinicie Windows.\n2. Haga clic con el botón derecho en los medidores.\n3. Elija la línea que empieza por \"Quitar lo que queda del servicio\".\n\nSi eso no ayuda, puede que \"{0}\" esté deshabilitado en este equipo. En ese caso, primero tiene que habilitarlo un administrador.",
        "Der Dienst wurde entfernt und teilt nichts mehr. Seine Firewallregel und seine Programmdatei sind noch auf diesem Computer, weil der Windows-Dienst „{0}“ nicht läuft.\n\n1. Starten Sie Windows neu.\n2. Klicken Sie mit der rechten Maustaste auf die Anzeigen.\n3. Wählen Sie die Zeile, die mit „Reste des Dienstes entfernen“ beginnt.\n\nWenn das nicht hilft, ist „{0}“ auf diesem Computer vielleicht deaktiviert. Dann muss ein Administrator den Dienst zuerst aktivieren.",
        "Le service est supprimé et ne partage plus rien. Sa règle de pare-feu et son fichier de programme sont encore sur cet ordinateur, car le service Windows « {0} » n'est pas en cours d'exécution.\n\n1. Redémarrez Windows.\n2. Faites un clic droit sur les compteurs.\n3. Choisissez la ligne qui commence par « Supprimer ce qui reste du service ».\n\nSi cela n'aide pas, « {0} » est peut-être désactivé sur cet ordinateur. Un administrateur doit alors d'abord l'activer.",
        "サービスは削除され、もう何も共有しません。Windows サービス「{0}」が実行されていないため、ファイアウォールの規則とプログラム ファイルはまだこのコンピューターにあります。\n\n1. Windows を再起動します。\n2. メーターを右クリックします。\n3. [サービスの残りを削除] で始まる行を選びます。\n\nそれでもうまくいかない場合は、このコンピューターで「{0}」が無効になっている可能性があります。その場合は、先に管理者が有効にする必要があります。",
    ],
];

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(text: &str) -> Vec<String> {
        let mut found: Vec<String> = (0..10).map(|i| format!("{{{i}}}")).filter(|m| text.contains(m.as_str())).collect();
        found.sort();
        found
    }

    #[test]
    fn every_translation_has_the_same_figures_and_no_english_is_repeated() {
        let mut seen = std::collections::HashSet::new();
        for row in TABLE {
            assert!(seen.insert(row[0]), "twice: {}", row[0]);
            for text in &row[1..] {
                assert!(!text.is_empty(), "empty for {}", row[0]);
                assert_eq!(marks(text), marks(row[0]), "{text}");
                assert_eq!(text.matches('\n').count(), row[0].matches('\n').count(), "{text}");
                assert_eq!(text.matches('&').count(), row[0].matches('&').count(), "{text}");
            }
        }
    }

    #[test]
    fn display_languages_are_matched_by_their_names() {
        let cases = [
            ("de-AT", Some(Lang::De)),
            ("fr-CA", Some(Lang::Fr)),
            ("es-419", Some(Lang::Es)),
            ("ja-JP", Some(Lang::Ja)),
            ("zh-CN", Some(Lang::Zh)),
            ("zh-Hans-SG", Some(Lang::Zh)),
            ("zh", Some(Lang::Zh)),
            ("zh-TW", None),
            ("zh-Hant-HK", None),
            ("en-GB", Some(Lang::En)),
            ("pt-BR", None),
        ];
        for (tag, lang) in cases {
            assert_eq!(Lang::from_tag(tag), lang, "{tag}");
        }
    }

    #[test]
    fn figures_are_put_in_and_unknown_words_stay_english() {
        assert_eq!(Lang::De.fill("{0} of {1} GB in use", &[&"1.0", &"8.0"]), "1.0 von 8.0 GB belegt");
        assert_eq!(Lang::Ja.fill("{0} of {1} GB in use", &[&"1.0", &"8.0"]), "8.0 GB 中 1.0 GB 使用中");
        assert_eq!(Lang::Fr.tr("not a known text"), "not a known text");
    }

    #[cfg(windows)]
    #[test]
    fn the_network_note_keeps_its_names() {
        let note = "Wi-Fi \u{b7} Home \u{b7} Intel Wi-Fi 6 + Other \u{b7} Tailscale";
        assert_eq!(connection(note).matches("Home").count(), 1);
        assert!(connection(note).contains("Intel Wi-Fi 6"));
        if current() == Lang::En {
            assert_eq!(connection(note), note);
        }
    }

    /// The texts that name a control quote it exactly as the control shows it.
    #[test]
    fn messages_quote_the_controls_they_name() {
        let shown = |lang: Lang, label: &'static str| {
            let text = lang.tr(label).replace('&', "");
            match text.find('(') {
                Some(i) if text.ends_with(')') && text.len() - i == 3 => text[..i].to_string(),
                _ => text,
            }
        };
        let quotes = [
            ("The meters show no temperatures now, so there is no temperature warning. To show them, choose a unit under \"Temperature\" in the meters' menu.", "Temperature"),
            ("There is no log yet. To start one:\n\n1. Right-click the meters.\n2. Choose \"Settings\".\n3. Tick \"Keep a log of the readings\".", "&Keep a log of the readings"),
            ("There is no log yet. To start one:\n\n1. Right-click the meters.\n2. Choose \"Settings\".\n3. Tick \"Keep a log of the readings\".", "Settings"),
            ("Nothing was changed, because other people who use this computer could change the program where it is now. This option needs a place that only you can change.\n\nTo put the program in such a place:\n\n1. Right-click the meters.\n2. Choose \"Install and start when I sign in\".\n3. Try again.", "Install and start when I sign in"),
            ("Show the processor temperature as well?\n\nYes: a small Windows service is added to this computer. A service is a program that runs in the background. This one takes the temperature from Intel's own service and passes it to the meters. Windows will ask for your approval once. If Intel's service gives no temperature here, nothing is added.\n\nNo: nothing is added. While the meters show no processor temperature, you can add it later:\n1. Right-click the meters.\n2. Open \"Temperature\".", "Temperature"),
            ("Taskbar System HUD could not be installed. The meters that are open now were started as an administrator, and this setup is not allowed to close them.\n\n1. Right-click the meters on the taskbar.\n2. Choose \"Close the meters\".\n3. Open this file again.", "Close the meters"),
        ];
        for lang in Lang::ALL {
            for (message, label) in quotes {
                let label = shown(lang, label);
                let message = lang.tr(message);
                assert!(message.to_lowercase().contains(&label.to_lowercase()), "{lang:?}: {label} in {message}");
            }
        }
    }

    /// A word that shares, wakes or deletes is asked for with its English wherever the source uses it. A new text
    /// about one of these has to be put on one side or the other here.
    #[cfg(windows)]
    #[test]
    fn no_safety_word_stands_without_its_english() {
        // What is no button and no question: what is so, what happened, and what the buttons are for.
        const SAID: [&str; 25] = [
            "{0} answers, but not with its readings ({1}). Type the address and port at which it shares its meters.",
            "{0} answers, but with the page of another program. Type the address and port at which it shares its meters.",
            "Some days in the archive could not be deleted. Please try again.",
            "Type this computer's own address and a port, such as 100.64.0.5:8770. Everybody who can reach it can read these meters. Windows may ask you to allow it. Leave it empty to share nothing.",
            "Wake",
            "Wake signal sent",
            "Type the addresses at which up to sixteen other computers share their meters. If the place you chose has no space, the meters move to where there is some. Click them or the icon to see all in a panel.",
            "Each day of the log is deleted after that time. The log can grow to about {0}. It uses {1} now.",
            "Sharing these meters at {0}",
            "Not sharing: this computer could not use {0} ({1}). It keeps trying. If this stays, please check the address in Settings.",
            "Hold Shift and drag to select a period, with Ctrl to add more. Esc clears it.",
            "Some days of the log could not be deleted. These folders still have days in them, or could not be reached:\n\n{0}\n\n1. If another program uses the days, close it.\n2. If a folder is on a drive that is not connected, connect the drive.\n3. Delete the days that are left in these folders.",
            "Your log is already deleted.",
            "The service that shares these meters while nobody is signed in is already removed.",
            // The menu's lines about the service before sign-in: the question that follows has the English.
            "Share at {0} even while nobody is signed in (Windows asks for approval)",
            "Share at {0} even while nobody is signed in (older version: choose this line to remove it, and add it again)",
            "A service still shares this computer's readings at {0} (choose this line to remove it)",
            "Share at {0} even while nobody is signed in (shares more than you show now: choose this line to remove it, and add it again)",
            "Share at {0} even while nobody is signed in (older version, and shares more than you show now: choose this line to remove it, and add it again)",
            "An older service still shares this computer's readings at {0} (choose this line to remove it)",
            "A service from the download shares this computer's readings at {0} (choose this line to read how to remove it)",
            // What became of it, or was not done.
            "The service stays as it was, because the approval was not given. It still shares these meters at {0}. It now does so at any hour, also while you are signed in. You can remove it in the meters' menu.",
            "A service stays on this computer when your meters are removed. Another person who uses this computer added it. It shares this computer's readings at {0}, even while nobody is signed in. That person can remove it in the menu of their meters. An administrator can remove it by hand. How to do that is at github.com/GeodeForge/taskbar-system-hud, under \"While nobody is signed in\".",
            "Nothing was changed, because the Windows service \"{0}\" is not running. The service that shares your meters needs a rule in Windows' firewall, and Windows cannot make that rule now.\n\n1. Restart Windows.\n2. Try again.\n\nIf that does not help, \"{0}\" may be disabled on this computer. An administrator then has to enable it first.",
            "The service is removed and no longer shares anything. Its firewall rule and its program file are still on this computer, because the Windows service \"{0}\" is not running.\n\n1. Restart Windows.\n2. Right-click the meters.\n3. Choose the line that begins with \"Remove what is left of the service\".\n\nIf that does not help, \"{0}\" may be disabled on this computer. An administrator then has to enable it first.",
        ];
        for [en, ..] in TABLE {
            let plain = en.to_lowercase().replace('&', "");
            let about = ["delet", "clear", "shar", "wake", "erase"].iter().any(|w| plain.contains(w));
            assert_eq!(about, SAFETY.contains(en) || SAID.contains(en), "{en}");
        }
        for en in SAFETY {
            assert!(index().contains_key(en), "{en}");
            for lang in Lang::ALL {
                let (button, question) = (lang.safe(en), lang.safe_question(en, &[&"{0}"]));
                let english = en.replace('&', "");
                assert!(button.replace('&', "").contains(&english) && question.contains(en), "{lang:?}: {button}");
                assert!(lang == Lang::En || button.starts_with(lang.tr(en)) && question.starts_with(lang.tr(en)), "{lang:?}: {button}");
                assert_eq!(button.matches('&').count(), en.matches('&').count());
            }
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut named = 0;
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if !path.extension().is_some_and(|e| e == "rs") || path.ends_with("lang.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for call in ["tr(\"", "fill(\""] {
                for (at, _) in text.match_indices(call) {
                    let asked = literal(&text[at + call.len()..]);
                    assert!(!SAFETY.contains(&asked.as_str()), "{}: {asked}", path.display());
                }
            }
            // One that has a name of its own is not asked for plainly by that name either.
            for (at, call) in text.match_indices("texts!(\"") {
                let line = text[..at].lines().last().unwrap_or("").trim_start_matches("pub ");
                let Some((name, _)) = line.strip_prefix("const ").and_then(|l| l.split_once(':')) else { continue };
                if SAFETY.contains(&literal(&text[at + call.len()..]).as_str()) {
                    named += 1;
                    assert!(!text.contains(&format!("tr({name}")) && !text.contains(&format!("fill({name}")), "{}: {name}", path.display());
                }
            }
        }
        assert_eq!(named, 10, "the questions at uninstall and about the service before sign-in");
    }

    /// English for good whatever Windows is set to, kept, and back again.
    #[cfg(windows)]
    #[test]
    fn english_can_be_chosen_in_place_of_windows_language() {
        let _own = crate::trial::Settings::new("language");
        for windows in Lang::ALL {
            kept::WINDOWS.set(Some(windows));
            reload();
            assert_eq!((current(), english_chosen()), (windows, false));
            assert!(crate::save_number(ENGLISH, 1));
            assert_eq!(reload(), windows != Lang::En);
            assert_eq!((current(), tr("Settings")), (Lang::En, "Settings"));
            assert!(!reload(), "nothing new");
            assert!(crate::save_number(ENGLISH, 0));
            assert_eq!(reload(), windows != Lang::En);
            assert_eq!(current(), windows);
        }
    }

    /// Every text that the source asks for by its English form is in the table, so none is left untranslated. It
    /// reads the source, so it runs where the source is: in the Windows build.
    #[cfg(windows)]
    #[test]
    fn every_text_the_source_asks_for_is_translated() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut asked = Vec::new();
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("lang.rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                for call in ["tr(\"", "fill(\"", "texts!(\"", "safe(\"", "safe_question(\""] {
                    for (at, _) in text.match_indices(call) {
                        // push_str(" is not a call of tr.
                        if text[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                            continue;
                        }
                        asked.push(literal(&text[at + call.len()..]));
                    }
                }
            }
        }
        assert!(asked.len() > 120, "{} found", asked.len());
        let missing: Vec<&String> = asked.iter().filter(|t| !index().contains_key(t.as_str())).collect();
        assert!(missing.is_empty(), "not translated: {missing:#?}");
    }

    /// The Linux web page carries its own words. Every text it asks for has all five translations, with the same
    /// figures, and its line about machine translation says what the Windows program says.
    #[cfg(windows)]
    #[test]
    fn the_web_page_has_every_text_in_every_language() {
        use windows::core::HSTRING;
        use windows::Data::Json::JsonObject;
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("linux");
        let script = std::fs::read_to_string(folder.join("page.js")).unwrap();
        let page = std::fs::read_to_string(folder.join("page.html")).unwrap();
        let json = script.split("const WORDS = ").nth(1).unwrap().split(";\n// END WORDS").next().unwrap();
        let words = JsonObject::Parse(&HSTRING::from(json)).unwrap();
        let mut asked: Vec<String> = Vec::new();
        for (at, _) in script.match_indices("tr(\"") {
            if !script[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                asked.push(literal(&script[at + 4..]));
            }
        }
        for piece in page.split("data-t>").skip(1) {
            asked.push(piece.split('<').next().unwrap().to_string());
        }
        for tag in page.split('<').filter(|t| t.contains("data-t-label")) {
            asked.push(tag.split("aria-label=\"").nth(1).unwrap().split('"').next().unwrap().to_string());
        }
        assert!(asked.len() > 30, "{}", asked.len());
        for (code, language) in [("zh", Lang::Zh), ("es", Lang::Es), ("de", Lang::De), ("fr", Lang::Fr), ("ja", Lang::Ja)] {
            let own = words.GetNamedObject(&HSTRING::from(code)).unwrap();
            for text in &asked {
                let said = own.GetNamedString(&HSTRING::from(text.as_str()));
                let said = said.unwrap_or_else(|_| panic!("{code}: no {text:?}")).to_string();
                assert_eq!(marks(&said), marks(text), "{code}: {said}");
            }
            let note = own.GetNamedString(&HSTRING::from(MACHINE)).unwrap().to_string();
            assert_eq!(note, language.tr(MACHINE));
        }
    }

    /// The display language decides, with English behind it: a Portuguese display with Spanish further down the list
    /// shows English, not Spanish.
    #[test]
    fn a_display_language_without_words_falls_back_to_english() {
        for list in [&["pt-BR", "es-ES"][..], &["zh-TW", "ja-JP"][..], &["nl-NL", "de-DE", "en-US"][..]] {
            println!("{list:?} -> {:?}", pick(list));
        }
        assert_eq!(pick(&["pt-BR", "es-ES"]), Lang::En);
        assert_eq!(pick(&["zh-TW", "ja-JP"]), Lang::En);
        assert_eq!(pick(&["de-CH", "en-US"]), Lang::De);
        assert_eq!(pick(&["", "ja-JP"]), Lang::Ja);
        assert_eq!(pick(&[]), Lang::En);
    }

    /// A figure holding "{1}" is left as it is: the names of services and devices are typed by a person.
    #[test]
    fn a_figure_with_braces_is_left_as_it_is() {
        assert_eq!(Lang::En.fill("{0} {1} ms", &[&"a{1}{2}{b", &7]), "a{1}{2}{b 7 ms");
        let text = Lang::En.fill("Taskbar System HUD {0} is already installed. Do you want to replace it with version {1}?\n\nYes: version {1} is installed, and your settings are kept.\n\nNo: nothing is changed, and version {0} opens.", &[&"9{1}", &"0.2.0"]);
        assert!(text.starts_with("Taskbar System HUD 9{1} is"), "{text}");
    }

    #[cfg(windows)]
    #[test]
    fn english_has_no_machine_note() {
        assert_eq!(Lang::En.machine_note(), "");
        assert!(!Lang::Zh.machine_note().is_empty());
    }

    /// Reads a Rust string literal up to its closing quote, with its escapes and line continuations.
    #[cfg(windows)]
    fn literal(rest: &str) -> String {
        let mut out = String::new();
        let mut chars = rest.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('\n') => {
                        while chars.peek().is_some_and(|c| c.is_whitespace()) {
                            chars.next();
                        }
                    }
                    Some(other) => out.push(other),
                    None => {}
                },
                c => out.push(c),
            }
        }
        out
    }
}
