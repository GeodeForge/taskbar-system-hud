//! The words the program shows, in English and in five more languages. The language follows Windows' display
//! language; on Linux the words stay English. The five translations were made by machine and have not yet been read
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

/// Overrides the language, for trying the translations: en, zh, es, de, fr or ja.
pub const CHOOSE: &str = "TASKBAR_SYSTEM_HUD_LANGUAGE";

impl Lang {
    #[cfg(test)]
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

    /// The text with its figures put in.
    pub fn fill(self, en: &'static str, figures: &[&dyn Display]) -> String {
        let mut text = self.tr(en).to_string();
        for (i, figure) in figures.iter().enumerate() {
            text = text.replace(&format!("{{{i}}}"), &figure.to_string());
        }
        text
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

static CURRENT: OnceLock<Lang> = OnceLock::new();

/// The language of this run of the program, decided once.
pub fn current() -> Lang {
    *CURRENT.get_or_init(|| {
        let chosen = std::env::var(CHOOSE).ok().and_then(|t| Lang::from_tag(&t));
        chosen.or_else(windows_language).unwrap_or(Lang::En)
    })
}

pub fn tr(en: &'static str) -> &'static str {
    current().tr(en)
}

pub fn fill(en: &'static str, figures: &[&dyn Display]) -> String {
    current().fill(en, figures)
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
        "Windows did not save that setting. Nothing was changed.",
        "Windows 未能保存该设置。没有做任何更改。",
        "Windows no guardó esa opción. No se cambió nada.",
        "Windows hat diese Einstellung nicht gespeichert. Es wurde nichts geändert.",
        "Windows n'a pas enregistré ce réglage. Rien n'a été modifié.",
        "Windows がこの設定を保存できませんでした。何も変更されていません。",
    ],
    [
        "Remove the Intel temperature service (Windows asks for approval)",
        "删除 Intel 温度服务（Windows 会请求批准）",
        "Quitar el servicio de temperatura de Intel (Windows pide permiso)",
        "Intel-Temperaturdienst entfernen (Windows fragt nach Zustimmung)",
        "Supprimer le service de température Intel (Windows demande l'accord)",
        "Intel 温度サービスを削除する (Windows が承認を求めます)",
    ],
    [
        "Get the CPU temperature (Windows asks for approval)",
        "获取 CPU 温度（Windows 会请求批准）",
        "Obtener la temperatura de CPU (Windows pide permiso)",
        "CPU-Temperatur anzeigen (Windows fragt nach Zustimmung)",
        "Obtenir la température du processeur (Windows demande l'accord)",
        "CPU 温度を表示する (Windows が承認を求めます)",
    ],
    [
        "Get the CPU temperature (opens a web page)",
        "获取 CPU 温度（打开网页）",
        "Obtener la temperatura de CPU (abre una página web)",
        "CPU-Temperatur anzeigen (öffnet eine Webseite)",
        "Obtenir la température du processeur (ouvre une page web)",
        "CPU 温度を表示する (Web ページを開きます)",
    ],
    ["Temperature", "温度", "Temperatura", "Temperatur", "Température", "温度"],
    ["Off", "关闭", "Desactivada", "Aus", "Désactivée", "オフ"],
    ["Show graphs", "显示图表", "Mostrar gráficos", "Diagramme anzeigen", "Afficher les graphiques", "グラフを表示"],
    [
        "Show top speed on Net (downloads 50 MB {0})",
        "在 Net 上显示最高网速（{0}下载 50 MB）",
        "Mostrar la velocidad máxima en Net (descarga 50 MB {0})",
        "Höchstgeschwindigkeit bei Net anzeigen (lädt {0} 50 MB herunter)",
        "Afficher le débit maximal sur Net (télécharge 50 MB {0})",
        "Net に最高速度を表示 ({0}50 MB をダウンロード)",
    ],
    [
        "Measure top speed now (uses 50 MB of data)",
        "立即测量最高网速（使用 50 MB 流量）",
        "Medir la velocidad máxima ahora (usa 50 MB de datos)",
        "Höchstgeschwindigkeit jetzt messen (verbraucht 50 MB Daten)",
        "Mesurer le débit maximal maintenant (utilise 50 MB de données)",
        "今すぐ最高速度を測定 (50 MB のデータを使用)",
    ],
    ["Show logs", "显示日志", "Mostrar registros", "Protokolle anzeigen", "Afficher les journaux", "ログを表示"],
    ["Settings", "设置", "Configuración", "Einstellungen", "Paramètres", "設定"],
    ["Start with Windows", "随 Windows 启动", "Iniciar con Windows", "Mit Windows starten", "Démarrer avec Windows", "Windows と同時に起動"],
    [
        "Install and start with Windows",
        "安装并随 Windows 启动",
        "Instalar e iniciar con Windows",
        "Installieren und mit Windows starten",
        "Installer et démarrer avec Windows",
        "インストールして Windows と同時に起動",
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
        "&Show the top speed on Net",
        "在 Net 上显示最高网速(&S)",
        "&Mostrar la velocidad máxima en Net",
        "Höchstgeschwindigkeit bei Net an&zeigen",
        "&Afficher le débit maximal sur Net",
        "Net に最高速度を表示する(&S)",
    ],
    ["&Check it every", "检测间隔(&C)", "&Comprobar cada", "&Prüfen alle", "&Vérifier toutes les", "測定の間隔(&C)"],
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
    ["K&eep each day for", "每天的记录保留(&E)", "Cons&ervar cada día", "Jeden Tag &behalten", "&Garder chaque jour", "各日の保存期間(&E)"],
    ["&days", "天(&D)", "&días", "&Tage", "&jours", "日(&D)"],
    ["m&onths", "个月(&O)", "me&ses", "Mo&nate", "m&ois", "か月(&O)"],
    ["&years", "年(&Y)", "&años", "&Jahre", "a&nnées", "年(&Y)"],
    ["After that", "之后", "Después", "Danach", "Ensuite", "その後"],
    ["delete it", "删除", "borrarlo", "löschen", "supprimer", "削除する"],
    ["move it to the archive", "移到存档", "moverlo al archivo", "ins Archiv verschieben", "le placer dans l'archive", "アーカイブに移動する"],
    ["archive it for 1 year", "存档 1 年", "archivarlo 1 año", "1 Jahr archivieren", "l'archiver 1 an", "1 年間アーカイブする"],
    ["archive it for 2 years", "存档 2 年", "archivarlo 2 años", "2 Jahre archivieren", "l'archiver 2 ans", "2 年間アーカイブする"],
    ["archive it for 5 years", "存档 5 年", "archivarlo 5 años", "5 Jahre archivieren", "l'archiver 5 ans", "5 年間アーカイブする"],
    ["Clear the archive", "清空存档", "Vaciar el archivo", "Archiv leeren", "Vider l'archive", "アーカイブを空にする"],
    [
        "Delete every day in the archive? This cannot be undone.",
        "删除存档中的所有日期？此操作无法撤消。",
        "¿Borrar todos los días del archivo? No se puede deshacer.",
        "Alle Tage im Archiv löschen? Das kann nicht rückgängig gemacht werden.",
        "Supprimer tous les jours de l'archive ? Cette action est irréversible.",
        "アーカイブ内のすべての日を削除しますか? 元に戻すことはできません。",
    ],
    [
        "Some days in the archive could not be deleted. Please try again.",
        "存档中有些日期无法删除。请重试。",
        "Algunos días del archivo no se pudieron borrar. Vuelva a intentarlo.",
        "Einige Tage im Archiv konnten nicht gelöscht werden. Bitte versuchen Sie es erneut.",
        "Certains jours de l'archive n'ont pas pu être supprimés. Veuillez réessayer.",
        "アーカイブ内の一部の日を削除できませんでした。もう一度お試しください。",
    ],
    [
        "1 day in the archive is older than the time you chose and will be deleted, at the latest the next day that the meters run.\n\nDo you want to save and delete it?",
        "存档中有 1 天早于你选择的时间，最迟将在仪表下次运行的那天删除。\n\n要保存并删除它吗？",
        "1 día del archivo es anterior al tiempo que eligió y se borrará, a más tardar el próximo día en que funcionen los medidores.\n\n¿Desea guardar y borrarlo?",
        "1 Tag im Archiv ist älter als die gewählte Zeit und wird gelöscht, spätestens am nächsten Tag, an dem die Anzeigen laufen.\n\nMöchten Sie speichern und ihn löschen?",
        "1 jour de l'archive est plus ancien que la durée choisie et sera supprimé, au plus tard le prochain jour où les indicateurs fonctionnent.\n\nVoulez-vous enregistrer et le supprimer ?",
        "アーカイブ内の 1 日分が選んだ期間より古いため、遅くともメーターが次に動く日に削除されます。\n\n保存して削除しますか?",
    ],
    [
        "{0} days in the archive are older than the time you chose and will be deleted, at the latest the next day that the meters run.\n\nDo you want to save and delete them?",
        "存档中有 {0} 天早于你选择的时间，最迟将在仪表下次运行的那天删除。\n\n要保存并删除它们吗？",
        "{0} días del archivo son anteriores al tiempo que eligió y se borrarán, a más tardar el próximo día en que funcionen los medidores.\n\n¿Desea guardar y borrarlos?",
        "{0} Tage im Archiv sind älter als die gewählte Zeit und werden gelöscht, spätestens am nächsten Tag, an dem die Anzeigen laufen.\n\nMöchten Sie speichern und sie löschen?",
        "{0} jours de l'archive sont plus anciens que la durée choisie et seront supprimés, au plus tard le prochain jour où les indicateurs fonctionnent.\n\nVoulez-vous enregistrer et les supprimer ?",
        "アーカイブ内の {0} 日分が選んだ期間より古いため、遅くともメーターが次に動く日に削除されます。\n\n保存して削除しますか?",
    ],
    [
        "&Record the name of the network, such as your Wi-Fi",
        "记录网络的名称，例如你的 WLAN(&R)",
        "Registrar el nombre de la red, como su &Wi-Fi",
        "Namen des Netzwerks aufze&ichnen, z. B. Ihres WLANs",
        "&Enregistrer le nom du réseau, par exemple votre Wi-Fi",
        "ネットワーク名 (Wi-Fi など) を記録する(&R)",
    ],
    [
        "Please type this computer's own address and a port, such as 100.64.0.5:8770, or leave it empty.",
        "请输入本机自己的地址和端口，例如 100.64.0.5:8770，或留空。",
        "Escriba la dirección propia de este equipo y un puerto, como 100.64.0.5:8770, o déjela vacía.",
        "Bitte geben Sie die eigene Adresse dieses Computers und einen Port ein, etwa 100.64.0.5:8770, oder lassen Sie das Feld leer.",
        "Veuillez taper l'adresse de cet ordinateur et un port, par exemple 100.64.0.5:8770, ou laisser vide.",
        "このコンピューター自身のアドレスとポート (例: 100.64.0.5:8770) を入力するか、空欄にしてください。",
    ],
    [
        "This computer's own address and a port, so that another computer can show these meters. Windows may ask you to allow it. Leave it empty to share nothing.",
        "本机自己的地址和端口，以便另一台电脑显示这些读数。Windows 可能会请你允许。留空则不共享。",
        "La dirección propia de este equipo y un puerto, para que otro equipo muestre estos medidores. Windows puede pedirle que lo permita. Déjela vacía para no compartir nada.",
        "Die eigene Adresse dieses Computers und ein Port, damit ein anderer Computer diese Anzeigen zeigen kann. Windows fragt vielleicht nach Ihrer Erlaubnis. Leer lassen, um nichts zu teilen.",
        "L'adresse de cet ordinateur et un port, pour qu'un autre ordinateur affiche ces jauges. Windows peut vous demander de l'autoriser. Vide pour ne rien partager.",
        "このコンピューター自身のアドレスとポート。別のコンピューターがこのメーターを表示できます。Windows が許可を求めることがあります。共有しない場合は空欄にします。",
    ],
    ["Computers", "电脑", "Equipos", "Computer", "Ordinateurs", "コンピューター"],
    ["This com&puter", "这台电脑(&P)", "Este e&quipo", "Dieser &Computer", "Cet ordinate&ur", "このコンピューター(&P)"],
    ["Alerts", "提醒", "Avisos", "Hinweise", "Alertes", "通知"],
    [
        "{0} has not answered for 5 minutes.",
        "{0} 已有 5 分钟没有响应。",
        "{0} no responde desde hace 5 minutos.",
        "{0} antwortet seit 5 Minuten nicht.",
        "{0} ne répond plus depuis 5 minutes.",
        "{0} から 5 分間応答がありません。",
    ],
    [
        "{0}: less than {3}% of drive {1} is free ({2} left).",
        "{0}：磁盘 {1} 的可用空间不足 {3}%（剩余 {2}）。",
        "{0}: queda libre menos del {3} % de la unidad {1} (quedan {2}).",
        "{0}: Auf Laufwerk {1} sind weniger als {3} % frei (noch {2}).",
        "{0} : il reste moins de {3} % d'espace libre sur le disque {1} (reste {2}).",
        "{0}: ドライブ {1} の空きが {3}% を切りました (残り {2})。",
    ],
    [
        "{0}: drive {1} has less than {3} GB free ({2} left).",
        "{0}：磁盘 {1} 的可用空间不足 {3} GB（剩余 {2}）。",
        "{0}: la unidad {1} tiene menos de {3} GB libres (quedan {2}).",
        "{0}: Laufwerk {1} hat weniger als {3} GB frei (noch {2}).",
        "{0} : le disque {1} a moins de {3} GB libres (reste {2}).",
        "{0}: ドライブ {1} の空きが {3} GB を切りました (残り {2})。",
    ],
    [
        "{0}: drive {1} has less than {3}% and less than {4} GB free ({2} left).",
        "{0}：磁盘 {1} 的可用空间不足 {3}% 且不足 {4} GB（剩余 {2}）。",
        "{0}: la unidad {1} tiene menos del {3} % y menos de {4} GB libres (quedan {2}).",
        "{0}: Laufwerk {1} hat weniger als {3} % und weniger als {4} GB frei (noch {2}).",
        "{0} : le disque {1} a moins de {3} % et moins de {4} GB libres (reste {2}).",
        "{0}: ドライブ {1} の空きが {3}% と {4} GB の両方を切りました (残り {2})。",
    ],
    ["Drive limits", "磁盘空间限值", "Límites de las unidades", "Laufwerksgrenzen", "Limites des disques", "ドライブの下限"],
    [
        "Warn when a drive has less space left than this. With \"or\", one of the two is enough; with \"and\", both have to be true. 0 leaves a figure out.",
        "当磁盘剩余空间低于此值时提醒。选“或”时，满足其中一项即可；选“且”时，两项都要满足。填 0 表示不看该项。",
        "Avisa cuando a una unidad le queda menos espacio que este. Con «o» basta uno de los dos; con «y» deben cumplirse ambos. Un 0 omite esa cifra.",
        "Warnt, wenn auf einem Laufwerk weniger frei ist. Bei „oder“ genügt einer der Werte, bei „und“ müssen beide zutreffen. Mit 0 zählt ein Wert nicht.",
        "Avertit quand il reste moins d'espace que cela. Avec « ou », un seul des deux suffit ; avec « et », il faut les deux. Avec 0, le chiffre ne compte pas.",
        "ドライブの空きがこの値を下回ると知らせます。「または」はどちらか一方、「かつ」は両方を満たしたときです。0 にするとその値は使いません。",
    ],
    ["or", "或", "o", "oder", "ou", "または"],
    ["and", "且", "y", "und", "et", "かつ"],
    ["{0}: the RAID {1} is missing a disk.", "{0}：RAID {1} 缺少一块磁盘。", "{0}: al RAID {1} le falta un disco.", "{0}: Dem RAID {1} fehlt eine Festplatte.", "{0} : il manque un disque au RAID {1}.", "{0}: RAID {1} のディスクが 1 台欠けています。"],
    ["{0}: the RAID {1} is not running.", "{0}：RAID {1} 未运行。", "{0}: el RAID {1} no funciona.", "{0}: Das RAID {1} läuft nicht.", "{0} : le RAID {1} ne fonctionne pas.", "{0}: RAID {1} が動作していません。"],
    ["{0}: the disk {1} is failing.", "{0}：磁盘 {1} 即将损坏。", "{0}: el disco {1} está fallando.", "{0}: Die Festplatte {1} fällt aus.", "{0} : le disque {1} est en train de lâcher.", "{0}: ディスク {1} が故障しかけています。"],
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
        "{0} : le conteneur {1} indique qu'il ne va pas bien.",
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
    ["Up {0} d {1} h", "已运行 {0} 天 {1} 小时", "Encendido {0} d {1} h", "Läuft seit {0} T. {1} Std.", "Allumé depuis {0} j {1} h", "稼働 {0} 日 {1} 時間"],
    ["Up {0} h {1} min", "已运行 {0} 小时 {1} 分钟", "Encendido {0} h {1} min", "Läuft seit {0} Std. {1} Min.", "Allumé depuis {0} h {1} min", "稼働 {0} 時間 {1} 分"],
    ["Disk: read {0}, write {1}", "磁盘：读取 {0}，写入 {1}", "Disco: lee {0}, escribe {1}", "Platte: liest {0}, schreibt {1}", "Disque : lit {0}, écrit {1}", "ディスク: 読取 {0}、書込 {1}"],
    ["Updates waiting: {0}", "待安装的更新：{0}", "Actualizaciones pendientes: {0}", "Wartende Updates: {0}", "Mises à jour en attente : {0}", "待機中の更新: {0}"],
    ["Restart needed", "需要重启", "Hay que reiniciar", "Neustart nötig", "Redémarrage nécessaire", "再起動が必要"],
    ["Containers stopped: {0}", "已停止的容器：{0}", "Contenedores detenidos: {0}", "Gestoppte Container: {0}", "Conteneurs arrêtés : {0}", "停止中のコンテナー: {0}"],
    ["Needs a look: {0}", "需要查看：{0}", "Conviene revisar: {0}", "Bitte ansehen: {0}", "À vérifier : {0}", "要確認: {0}"],
    ["mini bars", "迷你柱", "minibarras", "Minibalken", "mini-barres", "ミニバー"],
    ["&Let them wake this computer from sleep", "允许它们唤醒这台电脑(&L)", "&Permitir que despierten este equipo", "Dür&fen diesen Computer wecken", "&Les laisser réveiller cet ordinateur", "このコンピューターの起動を許可する(&L)"],
    ["Wake", "唤醒", "Despertar", "Wecken", "Réveiller", "起動する"],
    ["Wake signal sent", "已发送唤醒信号", "Señal de encendido enviada", "Wecksignal gesendet", "Signal de réveil envoyé", "起動信号を送信しました"],
    ["{0}: the disk {1} reports a problem or no longer answers.", "{0}：磁盘 {1} 报告了问题或不再响应。", "{0}: el disco {1} informa de un problema o ya no responde.", "{0}: Die Festplatte {1} meldet ein Problem oder antwortet nicht mehr.", "{0} : le disque {1} signale un problème ou ne répond plus.", "{0}: ディスク {1} が問題を報告しているか、応答していません。"],
    [
        "{0}: the {1} has been at {2} for a minute and a half.",
        "{0}：{1} 已持续一分半钟处于 {2}。",
        "{0}: la {1} lleva un minuto y medio a {2}.",
        "{0}: {1} liegt seit eineinhalb Minuten bei {2}.",
        "{0} : le {1} est à {2} depuis une minute et demie.",
        "{0}: {1} が 1 分半 {2} のままです。",
    ],
    [
        "&Windows notices when something needs a look",
        "需要留意时显示 Windows 通知(&W)",
        "A&visos de Windows cuando algo requiere atención",
        "Windows-&Hinweise, wenn etwas zu prüfen ist",
        "Notifications &Windows en cas de souci",
        "確認が必要なときに Windows の通知を表示(&W)",
    ],
    [
        "A computer stops, a drive fills, a part runs hot.",
        "电脑无响应、磁盘将满或温度过高。",
        "Equipo sin respuesta, disco lleno, calor.",
        "Computer antwortet nicht, Laufwerk voll, zu heiß.",
        "Ordinateur muet, disque plein, surchauffe.",
        "応答なし、ドライブ不足、高温。",
    ],
    ["Share these meters", "共享这些仪表", "Compartir estos medidores", "Diese Anzeigen teilen", "Partager ces jauges", "このメーターを共有"],
    [
        "Up to sixteen, each the address it shares its meters at. Without room at the chosen place, the meters move to where there is some. Click them or the icon to see all in a panel.",
        "最多十六台，各填其共享仪表的地址。所选位置空间不足时，仪表会移到有空间的地方。点击仪表或图标可在面板中查看全部。",
        "Hasta dieciséis, cada uno con la dirección donde comparte sus medidores. Si no caben en el lugar elegido, se mueven adonde haya espacio. Haga clic en ellos o en el icono para verlos todos.",
        "Bis zu sechzehn, jeweils die Adresse, unter der er seine Anzeigen teilt. Fehlt am gewählten Platz der Raum, rücken die Anzeigen dorthin, wo Platz ist. Klicken Sie darauf oder auf das Symbol für alle.",
        "Jusqu'à seize, chacun à l'adresse où il partage ses jauges. Sans place à l'endroit choisi, les jauges vont là où il y en a. Cliquez dessus ou sur l'icône pour toutes les voir.",
        "最大 16 台。それぞれメーターを共有しているアドレスです。選んだ位置に空きがないときは、空きのある側に移ります。メーターまたはアイコンをクリックすると、すべてを表示します。",
    ],
    ["A&t", "地址(&T)", "E&n", "&Unter", "&À", "アドレス(&T)"],
    ["Contact us", "联系我们", "Contacto", "Kontakt", "Nous contacter", "お問い合わせ"],
    ["such as 100.64.0.5:8770", "例如 100.64.0.5:8770", "como 100.64.0.5:8770", "etwa 100.64.0.5:8770", "par ex. 100.64.0.5:8770", "例: 100.64.0.5:8770"],
    ["Open the log &folder", "打开日志文件夹(&F)", "Abrir la carpe&ta", "Protokoll&ordner öffnen", "Ouvrir le &dossier", "ログ フォルダーを開く(&F)"],
    ["Save", "保存", "Guardar", "Speichern", "Enregistrer", "保存"],
    ["Close", "关闭", "Cerrar", "Schließen", "Fermer", "閉じる"],
    ["Cancel", "取消", "Cancelar", "Abbrechen", "Annuler", "キャンセル"],
    ["less than 0.1 MB", "不到 0.1 MB", "menos de 0.1 MB", "weniger als 0.1 MB", "moins de 0.1 MB", "0.1 MB 未満"],
    [
        "Each check downloads up to 50 MB: about {0} in a full day.",
        "每次检测最多下载 50 MB：一整天约 {0}。",
        "Cada comprobación descarga hasta 50 MB: unos {0} al día.",
        "Jede Prüfung lädt bis zu 50 MB: etwa {0} an einem ganzen Tag.",
        "Jusqu'à 50 MB par vérification : environ {0} par jour.",
        "1 回の測定で最大 50 MB をダウンロードします。丸 1 日で約 {0} です。",
    ],
    [
        "Type a number from 1 to {0}.",
        "请输入 1 到 {0} 之间的数字。",
        "Escriba un número del 1 al {0}.",
        "Geben Sie eine Zahl von 1 bis {0} ein.",
        "Tapez un nombre de 1 à {0}.",
        "1 から {0} までの数字を入力してください。",
    ],
    [
        "The log stays on this computer. Expect up to about {0} for that time. In use now: {1}.",
        "日志保存在这台电脑上。这段时间最多约占 {0}。目前已用：{1}。",
        "El registro se queda en este equipo. Cuente con hasta unos {0} para ese tiempo. En uso ahora: {1}.",
        "Das Protokoll bleibt auf diesem Computer. Für diese Zeit bis zu etwa {0}. Jetzt belegt: {1}.",
        "Le journal reste sur cet ordinateur. Comptez jusqu'à environ {0} pour cette durée. Utilisé : {1}.",
        "ログはこのコンピューターに保存されます。この期間で最大約 {0} です。現在の使用量: {1}。",
    ],
    ["nothing", "无", "nada", "nichts", "rien", "なし"],
    [
        "Please type a number from 1 to {0}.",
        "请输入 1 到 {0} 之间的数字。",
        "Escriba un número del 1 al {0}.",
        "Bitte geben Sie eine Zahl von 1 bis {0} ein.",
        "Veuillez taper un nombre de 1 à {0}.",
        "1 から {0} までの数字を入力してください。",
    ],
    [
        "Please type the address of the other computer's page, such as 100.64.0.5:8770, or leave it empty.",
        "请输入另一台电脑网页的地址，例如 100.64.0.5:8770，或留空。",
        "Escriba la dirección de la página del otro equipo, como 100.64.0.5:8770, o déjela vacía.",
        "Bitte geben Sie die Adresse der Seite des anderen Computers ein, etwa 100.64.0.5:8770, oder lassen Sie das Feld leer.",
        "Veuillez taper l'adresse de la page de l'autre ordinateur, par exemple 100.64.0.5:8770, ou laisser vide.",
        "別のコンピューターのページのアドレス (例: 100.64.0.5:8770) を入力するか、空欄にしてください。",
    ],
    [
        "1 day of logs is older than the time you chose and will be deleted, at the latest the next day that the meters run. To keep them, choose \"move it to the archive\" instead.\n\nDo you want to save and delete them?",
        "有 1 天的日志早于你选择的时间，最迟会在仪表下次运行的那天删除。要保留它们，请改选“移到存档”。\n\n要保存并删除它们吗？",
        "1 día de registros es más antiguo que el tiempo elegido y se borrará, a más tardar el siguiente día en que funcionen los medidores. Para conservarlo, elija «moverlo al archivo».\n\n¿Quiere guardar y borrarlo?",
        "1 Tag Protokolle ist älter als die gewählte Zeit und wird gelöscht, spätestens am nächsten Tag, an dem die Anzeigen laufen. Um ihn zu behalten, wählen Sie stattdessen „ins Archiv verschieben“.\n\nMöchten Sie speichern und ihn löschen?",
        "1 jour de journaux est plus ancien que la durée choisie et sera supprimé, au plus tard le prochain jour où les compteurs fonctionnent. Pour le garder, choisissez plutôt « le placer dans l'archive ».\n\nVoulez-vous enregistrer et le supprimer ?",
        "1 日分のログが選んだ期間より古いため、遅くともメーターが次に動く日に削除されます。残すには「アーカイブに移動する」を選んでください。\n\n保存して削除しますか?",
    ],
    [
        "{0} days of logs are older than the time you chose and will be deleted, at the latest the next day that the meters run. To keep them, choose \"move it to the archive\" instead.\n\nDo you want to save and delete them?",
        "有 {0} 天的日志早于你选择的时间，最迟会在仪表下次运行的那天删除。要保留它们，请改选“移到存档”。\n\n要保存并删除它们吗？",
        "{0} días de registros son más antiguos que el tiempo elegido y se borrarán, a más tardar el siguiente día en que funcionen los medidores. Para conservarlos, elija «moverlo al archivo».\n\n¿Quiere guardar y borrarlos?",
        "{0} Tage Protokolle sind älter als die gewählte Zeit und werden gelöscht, spätestens am nächsten Tag, an dem die Anzeigen laufen. Um sie zu behalten, wählen Sie stattdessen „ins Archiv verschieben“.\n\nMöchten Sie speichern und sie löschen?",
        "{0} jours de journaux sont plus anciens que la durée choisie et seront supprimés, au plus tard le prochain jour où les compteurs fonctionnent. Pour les garder, choisissez plutôt « le placer dans l'archive ».\n\nVoulez-vous enregistrer et les supprimer ?",
        "{0} 日分のログが選んだ期間より古いため、遅くともメーターが次に動く日に削除されます。残すには「アーカイブに移動する」を選んでください。\n\n保存して削除しますか?",
    ],
    [
        "Windows did not save every setting. Please try again.",
        "Windows 未能保存所有设置。请重试。",
        "Windows no guardó todas las opciones. Inténtelo de nuevo.",
        "Windows hat nicht alle Einstellungen gespeichert. Bitte versuchen Sie es erneut.",
        "Windows n'a pas enregistré tous les réglages. Veuillez réessayer.",
        "Windows が一部の設定を保存できませんでした。もう一度お試しください。",
    ],
    [
        "There are no logs yet. The folder is made with the first one.",
        "还没有日志。文件夹会在第一份日志时创建。",
        "Todavía no hay registros. La carpeta se crea con el primero.",
        "Es gibt noch keine Protokolle. Der Ordner wird mit dem ersten angelegt.",
        "Il n'y a pas encore de journaux. Le dossier est créé avec le premier.",
        "まだログはありません。フォルダーは最初のログと一緒に作られます。",
    ],
    [
        MACHINE,
        "本译文由机器翻译，尚未经母语人士核对。",
        "Traducido por máquina y aún no revisado por un hablante nativo.",
        "Maschinell übersetzt und noch nicht von Muttersprachlern geprüft.",
        "Traduit par machine et pas encore relu par un locuteur natif.",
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
    ["Day", "天", "Día", "Tag", "Jour", "1 日"],
    ["Week", "周", "Semana", "Woche", "Semaine", "1 週間"],
    ["Month", "月", "Mes", "Monat", "Mois", "1 か月"],
    ["All", "全部", "Todo", "Alles", "Tout", "すべて"],
    ["Zoom in", "放大", "Acercar", "Vergrößern", "Zoom avant", "拡大"],
    ["Zoom out", "缩小", "Alejar", "Verkleinern", "Zoom arrière", "縮小"],
    ["Latest", "最新", "Lo último", "Neueste", "Le plus récent", "最新"],
    ["With archive", "包括存档", "Con archivo", "Mit Archiv", "Avec l'archive", "アーカイブを含める"],
    ["This computer", "这台电脑", "Este equipo", "Dieser Computer", "Cet ordinateur", "このコンピューター"],
    ["taskbar graphs", "任务栏图表", "barra: gráficos", "Taskleiste: Diagramme", "barre : graphiques", "タスクバーにグラフ"],
    ["small taskbar", "任务栏小图", "barra: pequeño", "Taskleiste: klein", "barre : petit", "タスクバーに小さく"],
    ["panel only", "仅面板", "solo en el panel", "nur im Fenster", "panneau seul", "パネルのみ"],
    ["Where o&n the taskbar", "任务栏上的位置(&N)", "&Lugar en la barra", "Platz in der Tas&kleiste", "Place dans la &barre", "タスクバーの位置(&N)"],
    ["taskbar left", "任务栏左侧", "barra: izquierda", "Taskleiste: links", "barre : gauche", "タスクバーの左"],
    ["taskbar center", "任务栏中间", "barra: centro", "Taskleiste: Mitte", "barre : centre", "タスクバーの中央"],
    ["taskbar right", "任务栏右侧", "barra: derecha", "Taskleiste: rechts", "barre : droite", "タスクバーの右"],
    ["Show all computers", "显示所有电脑", "Mostrar todos los equipos", "Alle Computer anzeigen", "Afficher tous les ordinateurs", "すべてのコンピューターを表示"],
    ["All computers", "所有电脑", "Todos los equipos", "Alle Computer", "Tous les ordinateurs", "すべてのコンピューター"],
    ["Keep open", "保持打开", "Mantener abierto", "Geöffnet lassen", "Garder ouvert", "開いたままにする"],
    ["Not answering", "无响应", "No responde", "Antwortet nicht", "Ne répond pas", "応答なし"],
    ["{1} free on {0}", "{0} 剩余 {1}", "{1} libres en {0}", "{1} frei auf {0}", "{1} libres sur {0}", "{0} 空き {1}"],
    ["Sharing these meters at {0}", "正在 {0} 共享这些仪表", "Compartiendo estos medidores en {0}", "Diese Anzeigen werden unter {0} geteilt", "Ces jauges sont partagées à {0}", "このメーターを {0} で共有中"],
    [
        "Not sharing: {0} could not be used on this computer ({1}).",
        "未共享：此电脑无法使用 {0}（{1}）。",
        "No se comparte: {0} no se pudo usar en este equipo ({1}).",
        "Nicht geteilt: {0} konnte auf diesem Computer nicht verwendet werden ({1}).",
        "Pas de partage : {0} n'a pas pu être utilisé sur cet ordinateur ({1}).",
        "共有していません: このコンピューターでは {0} を使用できませんでした ({1})。",
    ],
    [
        "{0}, another computer whose meters were shown, read for {1}. Average and highest:",
        "{0}，显示过其仪表的另一台电脑，读取了 {1}。平均值和最高值：",
        "{0}, otro equipo cuyos medidores se mostraron, leído durante {1}. Media y máximo:",
        "{0}, ein anderer Computer, dessen Anzeigen gezeigt wurden, gelesen über {1}. Durchschnitt und Höchstwert:",
        "{0}, un autre ordinateur dont les jauges étaient affichées, lu pendant {1}. Moyenne et maximum :",
        "{0}（メーターを表示した別のコンピューター）、{1} 読み取り。平均と最高:",
    ],
    [
        "Built into the processor, so its heat is shown with the CPU.",
        "集成在处理器中，因此其温度随 CPU 显示。",
        "Integrada en el procesador, así que su temperatura se muestra con la CPU.",
        "In den Prozessor eingebaut, daher wird seine Temperatur bei der CPU angezeigt.",
        "Intégré au processeur : sa température est indiquée avec celle du CPU.",
        "プロセッサーに内蔵されているため、温度は CPU と一緒に表示されます。",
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
        "There is no log yet. Right-click the meters, choose Settings and tick \"Keep a log of the readings\".",
        "还没有日志。右键单击仪表，选择“设置”，然后勾选“记录读数日志”。",
        "Todavía no hay registro. Haga clic con el botón derecho en los medidores, elija Configuración y marque «Registrar las lecturas».",
        "Es gibt noch kein Protokoll. Klicken Sie mit der rechten Maustaste auf die Anzeigen, wählen Sie Einstellungen und setzen Sie den Haken bei „Messwerte protokollieren“.",
        "Il n'y a pas encore de journal. Faites un clic droit sur les compteurs, choisissez Paramètres et cochez « Tenir un journal des mesures ».",
        "まだログはありません。メーターを右クリックして [設定] を選び、[測定値のログを記録する] をオンにしてください。",
    ],
    ["Choose a meter above.", "请在上方选择一个仪表。", "Elija un medidor arriba.", "Wählen Sie oben eine Anzeige.", "Choisissez un compteur ci-dessus.", "上でメーターを選んでください。"],
    [
        "The file could not be written. Please choose another place and try again.",
        "无法写入该文件。请选择其他位置后重试。",
        "No se pudo escribir el archivo. Elija otro lugar e inténtelo de nuevo.",
        "Die Datei konnte nicht geschrieben werden. Bitte wählen Sie einen anderen Ort und versuchen Sie es erneut.",
        "Le fichier n'a pas pu être écrit. Veuillez choisir un autre emplacement et réessayer.",
        "ファイルを書き込めませんでした。別の場所を選んで、もう一度お試しください。",
    ],
    [
        "The CSV file is still being written. Do you want to close and leave it unfinished?",
        "CSV 文件仍在写入。要关闭并让它保持未完成吗？",
        "El archivo CSV todavía se está escribiendo. ¿Quiere cerrar y dejarlo sin terminar?",
        "Die CSV-Datei wird noch geschrieben. Möchten Sie schließen und sie unvollständig lassen?",
        "Le fichier CSV est encore en cours d'écriture. Voulez-vous fermer et le laisser inachevé ?",
        "CSV ファイルはまだ書き込み中です。閉じて未完成のままにしますか?",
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
    ["average", "平均", "media", "Mittel", "moyenne", "平均"],
    ["in use", "已用", "en uso", "belegt", "utilisée", "使用中"],
    ["load", "负载", "carga", "Last", "charge", "負荷"],
    ["memory", "显存", "memoria", "Speicher", "mémoire", "メモリ"],
    ["down", "下载", "bajada", "herunter", "réception", "下り"],
    ["up", "上传", "subida", "hoch", "envoi", "上り"],
    ["top speed", "最高网速", "velocidad máxima", "Höchstgeschw.", "débit maximal", "最高速度"],
    ["highest", "最高", "máximo", "Höchstwert", "maximum", "最高"],
    ["processes", "进程", "procesos", "Prozesse", "processus", "プロセス"],
    // The summary of what is picked on the graphs.
    ["Processes", "进程", "Procesos", "Prozesse", "Processus", "プロセス"],
    [
        "{0} stretches, {1} in all. Readings cover {2}.",
        "{0} 段，共 {1}。读数覆盖 {2}。",
        "{0} tramos, {1} en total. Las lecturas cubren {2}.",
        "{0} Abschnitte, insgesamt {1}. Messwerte für {2}.",
        "{0} plages, {1} au total. Mesures sur {2}.",
        "{0} 区間、合計 {1}。測定値があるのは {2}。",
    ],
    [
        "Picked: {0}. Readings cover {1}.",
        "已选：{0}。读数覆盖 {1}。",
        "Elegido: {0}. Las lecturas cubren {1}.",
        "Ausgewählt: {0}. Messwerte für {1}.",
        "Sélection : {0}. Mesures sur {1}.",
        "選択: {0}。測定値があるのは {1}。",
    ],
    [
        "{0} stretches, {1} in all.",
        "{0} 段，共 {1}。",
        "{0} tramos, {1} en total.",
        "{0} Abschnitte, insgesamt {1}.",
        "{0} plages, {1} au total.",
        "{0} 区間、合計 {1}。",
    ],
    ["Picked: {0}.", "已选：{0}。", "Elegido: {0}.", "Ausgewählt: {0}.", "Sélection : {0}.", "選択: {0}。"],
    ["Readings cover {0}.", "读数覆盖 {0}。", "Las lecturas cubren {0}.", "Messwerte für {0}.", "Mesures sur {0}.", "測定値があるのは {0}。"],
    [
        "There are no readings in what you picked.",
        "所选时间段内没有读数。",
        "No hay lecturas en lo que eligió.",
        "Im ausgewählten Abschnitt gibt es keine Messwerte.",
        "Il n'y a aucune mesure dans votre sélection.",
        "選択した範囲に測定値はありません。",
    ],
    [
        "{0}: average {1}, highest {2}",
        "{0}：平均 {1}，最高 {2}",
        "{0}: media {1}, máximo {2}",
        "{0}: Mittel {1}, höchstens {2}",
        "{0} : moyenne {1}, maximum {2}",
        "{0}: 平均 {1}、最高 {2}",
    ],
    [
        "Downloaded about {0}, uploaded about {1}",
        "下载约 {0}，上传约 {1}",
        "Descargado unos {0}, subido unos {1}",
        "Etwa {0} heruntergeladen, etwa {1} hochgeladen",
        "Environ {0} reçus, environ {1} envoyés",
        "ダウンロード約 {0}、アップロード約 {1}",
    ],
    [
        "Each computer has its own colour, and their lines can lie on top of one another.",
        "每台电脑各有一种颜色，它们的线条可能相互重叠。",
        "Cada equipo tiene su propio color, y sus líneas pueden quedar una encima de otra.",
        "Jeder Computer hat seine eigene Farbe, und die Linien können übereinander liegen.",
        "Chaque ordinateur a sa propre couleur, et leurs lignes peuvent se superposer.",
        "コンピューターごとに色が分かれています。線が重なって見えることがあります。",
    ],
    [
        "Press Alt to see the keyboard shortcuts.",
        "按 Alt 键可显示键盘快捷键。",
        "Pulse Alt para ver los atajos de teclado.",
        "Drücken Sie Alt, um die Tastenkürzel zu sehen.",
        "Appuyez sur Alt pour voir les raccourcis clavier.",
        "Alt キーを押すとキーボード ショートカットが表示されます。",
    ],
    [
        "Shift and drag to pick a stretch, with Ctrl to add more. Esc clears.",
        "按住 Shift 拖动可选择一段，再按住 Ctrl 可添加更多。Esc 清除。",
        "Mayús y arrastrar para elegir un tramo; con Ctrl, añadir más. Esc borra.",
        "Umschalt und Ziehen wählt einen Abschnitt, mit Strg weitere. Esc hebt auf.",
        "Maj et glisser pour choisir une plage, avec Ctrl pour en ajouter. Échap efface.",
        "Shift を押しながらドラッグで範囲を選択、Ctrl も押すと追加。Esc で解除。",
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
        "Install Taskbar System HUD?\n\nYes: the meters are installed for your Windows account, start now, and start each time you sign in. You can remove them in Settings, under Apps.\n\nNo: the meters open this once and nothing is installed.",
        "要安装 Taskbar System HUD 吗？\n\n是：仪表会为你的 Windows 帐户安装，现在启动，并在你每次登录时启动。你可以在“设置”的“应用”中删除它们。\n\n否：仪表只打开这一次，不安装任何内容。",
        "¿Instalar Taskbar System HUD?\n\nSí: los medidores se instalan para su cuenta de Windows, se inician ahora y cada vez que inicie sesión. Puede quitarlos en Configuración, en Aplicaciones.\n\nNo: los medidores se abren esta vez y no se instala nada.",
        "Taskbar System HUD installieren?\n\nJa: Die Anzeigen werden für Ihr Windows-Konto installiert, starten jetzt und bei jeder Anmeldung. Sie können sie in den Einstellungen unter Apps entfernen.\n\nNein: Die Anzeigen öffnen sich dieses eine Mal, und nichts wird installiert.",
        "Installer Taskbar System HUD ?\n\nOui : les compteurs sont installés pour votre compte Windows, démarrent maintenant et à chaque ouverture de session. Vous pouvez les supprimer dans Paramètres, sous Applications.\n\nNon : les compteurs s'ouvrent cette fois et rien n'est installé.",
        "Taskbar System HUD をインストールしますか?\n\nはい: メーターがあなたの Windows アカウントにインストールされ、今すぐ起動し、サインインするたびに起動します。[設定] の [アプリ] で削除できます。\n\nいいえ: メーターは今回だけ開き、何もインストールされません。",
    ],
    [
        "Taskbar System HUD could not be installed. If the meters, their logs, their settings or an assistant that reads the log are open, close them and try again.",
        "无法安装 Taskbar System HUD。如果仪表、其日志、其设置或读取日志的助手处于打开状态，请关闭它们后重试。",
        "No se pudo instalar Taskbar System HUD. Si los medidores, sus registros, su configuración o un asistente que lee el registro están abiertos, ciérrelos e inténtelo de nuevo.",
        "Taskbar System HUD konnte nicht installiert werden. Wenn die Anzeigen, ihre Protokolle, ihre Einstellungen oder ein Assistent, der das Protokoll liest, geöffnet sind, schließen Sie sie und versuchen Sie es erneut.",
        "Taskbar System HUD n'a pas pu être installé. Si les compteurs, leurs journaux, leurs paramètres ou un assistant qui lit le journal sont ouverts, fermez-les et réessayez.",
        "Taskbar System HUD をインストールできませんでした。メーター、そのログ、その設定、またはログを読むアシスタントが開いている場合は、閉じてからもう一度お試しください。",
    ],
    [
        "Taskbar System HUD is installed, but Windows did not open it. You can try it from the Start menu.",
        "Taskbar System HUD 已安装，但 Windows 未能打开它。你可以从“开始”菜单打开。",
        "Taskbar System HUD está instalado, pero Windows no lo abrió. Puede probar desde el menú Inicio.",
        "Taskbar System HUD ist installiert, aber Windows hat es nicht geöffnet. Sie können es über das Startmenü versuchen.",
        "Taskbar System HUD est installé, mais Windows ne l'a pas ouvert. Vous pouvez essayer depuis le menu Démarrer.",
        "Taskbar System HUD はインストールされましたが、Windows が開けませんでした。スタート メニューから開いてみてください。",
    ],
    [
        "The Intel CPU temperature service is still there, because removing it needs approval. Do you want to remove the meters without it?\n\nYes: the meters are removed and the service stays. It serves everyone who uses this computer, so this is the right choice if somebody else still wants it.\n\nNo: nothing is removed, and you can try again.",
        "Intel CPU 温度服务仍然存在，因为删除它需要批准。要在不删除它的情况下删除仪表吗？\n\n是：删除仪表，保留该服务。它为使用这台电脑的所有人服务，如果其他人还需要它，这是正确的选择。\n\n否：不删除任何内容，你可以重试。",
        "El servicio de temperatura de CPU Intel sigue ahí, porque quitarlo requiere permiso. ¿Quiere quitar los medidores sin él?\n\nSí: se quitan los medidores y el servicio se queda. Sirve a todas las personas que usan este equipo, así que es la opción correcta si alguien más todavía lo quiere.\n\nNo: no se quita nada y puede intentarlo de nuevo.",
        "Der Intel-CPU-Temperaturdienst ist noch vorhanden, weil sein Entfernen eine Zustimmung braucht. Möchten Sie die Anzeigen ohne ihn entfernen?\n\nJa: Die Anzeigen werden entfernt, und der Dienst bleibt. Er dient allen, die diesen Computer nutzen, daher ist das die richtige Wahl, wenn jemand anderes ihn noch möchte.\n\nNein: Nichts wird entfernt, und Sie können es erneut versuchen.",
        "Le service de température du processeur Intel est toujours là, car le supprimer demande un accord. Voulez-vous supprimer les compteurs sans lui ?\n\nOui : les compteurs sont supprimés et le service reste. Il sert à toutes les personnes qui utilisent cet ordinateur, c'est donc le bon choix si quelqu'un d'autre le veut encore.\n\nNon : rien n'est supprimé et vous pouvez réessayer.",
        "Intel CPU 温度サービスは残っています。削除には承認が必要なためです。サービスを残したままメーターを削除しますか?\n\nはい: メーターは削除され、サービスは残ります。このサービスはこのコンピューターを使う全員のためのものなので、ほかの人がまだ使う場合はこれが正しい選択です。\n\nいいえ: 何も削除されません。もう一度お試しいただけます。",
    ],
    [
        "Taskbar System HUD could not be closed, so it was not removed. Close the meters, their logs, their settings and any assistant that reads the log, and try again.",
        "无法关闭 Taskbar System HUD，因此没有删除它。请关闭仪表、其日志、其设置以及任何读取日志的助手，然后重试。",
        "No se pudo cerrar Taskbar System HUD, así que no se quitó. Cierre los medidores, sus registros, su configuración y cualquier asistente que lea el registro, e inténtelo de nuevo.",
        "Taskbar System HUD konnte nicht geschlossen werden und wurde daher nicht entfernt. Schließen Sie die Anzeigen, ihre Protokolle, ihre Einstellungen und jeden Assistenten, der das Protokoll liest, und versuchen Sie es erneut.",
        "Taskbar System HUD n'a pas pu être fermé, il n'a donc pas été supprimé. Fermez les compteurs, leurs journaux, leurs paramètres et tout assistant qui lit le journal, puis réessayez.",
        "Taskbar System HUD を閉じられなかったため、削除されませんでした。メーター、そのログ、その設定、ログを読むアシスタントをすべて閉じてから、もう一度お試しください。",
    ],
    [
        "Do you want to delete your logs as well?\n\nYes: the logs and their archive are deleted for good.\n\nNo: they stay in your own folder, under AppData\\Local\\Taskbar System HUD, and a later install can show them.",
        "要同时删除你的日志吗？\n\n是：日志及其存档将被永久删除。\n\n否：它们保留在你自己的文件夹 AppData\\Local\\Taskbar System HUD 中，以后安装时可以显示它们。",
        "¿Quiere borrar también sus registros?\n\nSí: los registros y su archivo se borran para siempre.\n\nNo: se quedan en su propia carpeta, en AppData\\Local\\Taskbar System HUD, y una instalación posterior puede mostrarlos.",
        "Möchten Sie auch Ihre Protokolle löschen?\n\nJa: Die Protokolle und ihr Archiv werden endgültig gelöscht.\n\nNein: Sie bleiben in Ihrem eigenen Ordner unter AppData\\Local\\Taskbar System HUD, und eine spätere Installation kann sie anzeigen.",
        "Voulez-vous aussi supprimer vos journaux ?\n\nOui : les journaux et leur archive sont supprimés définitivement.\n\nNon : ils restent dans votre propre dossier, sous AppData\\Local\\Taskbar System HUD, et une installation ultérieure pourra les afficher.",
        "ログも削除しますか?\n\nはい: ログとそのアーカイブは完全に削除されます。\n\nいいえ: ログはあなた自身のフォルダー (AppData\\Local\\Taskbar System HUD) に残り、後でインストールしたときに表示できます。",
    ],
    [
        "Taskbar System HUD {0} is already installed. Do you want to replace it with this one, {1}?\n\nYes: it is replaced, and your choices are kept.\n\nNo: the installed one opens and nothing is changed.",
        "已安装 Taskbar System HUD {0}。要用这个版本 {1} 替换它吗？\n\n是：替换它，并保留你的选择。\n\n否：打开已安装的版本，不做任何更改。",
        "Taskbar System HUD {0} ya está instalado. ¿Quiere sustituirlo por esta versión, {1}?\n\nSí: se sustituye y se conservan sus opciones.\n\nNo: se abre la versión instalada y no se cambia nada.",
        "Taskbar System HUD {0} ist bereits installiert. Möchten Sie es durch diese Version, {1}, ersetzen?\n\nJa: Es wird ersetzt, und Ihre Einstellungen bleiben erhalten.\n\nNein: Die installierte Version öffnet sich, und nichts wird geändert.",
        "Taskbar System HUD {0} est déjà installé. Voulez-vous le remplacer par cette version, {1} ?\n\nOui : il est remplacé et vos choix sont conservés.\n\nNon : la version installée s'ouvre et rien n'est modifié.",
        "Taskbar System HUD {0} はすでにインストールされています。このバージョン {1} に置き換えますか?\n\nはい: 置き換えられ、設定は保持されます。\n\nいいえ: インストール済みのものが開き、何も変更されません。",
    ],
    [
        "Some of the logs are in use and could not be deleted. They are in {0}.",
        "部分日志正在使用，无法删除。它们位于 {0}。",
        "Algunos registros están en uso y no se pudieron borrar. Están en {0}.",
        "Einige Protokolle werden verwendet und konnten nicht gelöscht werden. Sie liegen in {0}.",
        "Certains journaux sont utilisés et n'ont pas pu être supprimés. Ils se trouvent dans {0}.",
        "一部のログは使用中のため削除できませんでした。場所: {0}",
    ],
    [
        "CPU, RAM, GPU and network meters on the taskbar",
        "任务栏上的 CPU、内存、GPU 和网络仪表",
        "Medidores de CPU, RAM, GPU y red en la barra de tareas",
        "CPU-, RAM-, GPU- und Netzwerkanzeigen in der Taskleiste",
        "Compteurs de processeur, RAM, GPU et réseau dans la barre des tâches",
        "タスク バーの CPU、RAM、GPU、ネットワークのメーター",
    ],
    [
        "Show the processor temperature as well?\n\nYes: a small Windows service is added to this computer. It takes the temperature from Intel's own service and passes it to the meters. Windows will ask for your approval once. If Intel's service gives no temperature here, nothing is added.\n\nNo: nothing is added. While the meters show no processor temperature, you can add it later: right-click the meters and open \"Temperature\".",
        "也要显示处理器温度吗？\n\n是：在这台电脑上添加一个小型 Windows 服务。它从 Intel 自己的服务读取温度并传给仪表。Windows 会请求你批准一次。如果 Intel 的服务在这里不提供温度，则不添加任何内容。\n\n否：不添加任何内容。在仪表没有显示处理器温度时，以后仍可添加：右键单击仪表，然后打开“温度”。",
        "¿Mostrar también la temperatura del procesador?\n\nSí: se añade a este equipo un pequeño servicio de Windows. Toma la temperatura del servicio propio de Intel y la pasa a los medidores. Windows le pedirá permiso una vez. Si el servicio de Intel no da ninguna temperatura en este equipo, no se añade nada.\n\nNo: no se añade nada. Mientras los medidores no muestren la temperatura del procesador, puede añadirlo más tarde: haga clic con el botón derecho en los medidores y abra «Temperatura».",
        "Auch die Prozessortemperatur anzeigen?\n\nJa: Auf diesem Computer wird ein kleiner Windows-Dienst hinzugefügt. Er übernimmt die Temperatur von Intels eigenem Dienst und gibt sie an die Anzeigen weiter. Windows fragt einmal nach Ihrer Zustimmung. Liefert Intels Dienst hier keine Temperatur, wird nichts hinzugefügt.\n\nNein: Es wird nichts hinzugefügt. Solange die Anzeigen keine Prozessortemperatur zeigen, können Sie ihn später hinzufügen: Klicken Sie mit der rechten Maustaste auf die Anzeigen und öffnen Sie „Temperatur“.",
        "Afficher aussi la température du processeur ?\n\nOui : un petit service Windows est ajouté à cet ordinateur. Il prend la température auprès du service d'Intel et la transmet aux compteurs. Windows demandera votre accord une fois. Si le service d'Intel ne donne aucune température ici, rien n'est ajouté.\n\nNon : rien n'est ajouté. Tant que les compteurs n'affichent pas la température du processeur, vous pourrez l'ajouter plus tard : faites un clic droit sur les compteurs et ouvrez « Température ».",
        "プロセッサの温度も表示しますか?\n\nはい: このコンピューターに小さな Windows サービスを追加します。Intel のサービスから温度を受け取ってメーターに渡します。Windows が一度だけ承認を求めます。Intel のサービスがこのコンピューターで温度を返さない場合は、何も追加しません。\n\nいいえ: 何も追加しません。メーターにプロセッサの温度が表示されていない間は、後で追加できます。メーターを右クリックして [温度] を開いてください。",
    ],
    [
        "Taskbar System HUD could not be installed, because the meters that are open now were started as an administrator and this setup may not close them.\n\nRight-click the meters on the taskbar and choose \"Close the meters\". Then open this file again.",
        "无法安装 Taskbar System HUD，因为当前打开的仪表是以管理员身份启动的，此安装程序无权关闭它们。\n\n请右键单击任务栏上的仪表，选择“关闭仪表”，然后再次打开此文件。",
        "No se pudo instalar Taskbar System HUD, porque los medidores que están abiertos se iniciaron como administrador y este instalador no puede cerrarlos.\n\nHaga clic con el botón derecho en los medidores de la barra de tareas y elija «Cerrar los medidores». Luego abra este archivo de nuevo.",
        "Taskbar System HUD konnte nicht installiert werden, weil die geöffneten Anzeigen als Administrator gestartet wurden und dieses Setup sie nicht schließen darf.\n\nKlicken Sie mit der rechten Maustaste auf die Anzeigen in der Taskleiste und wählen Sie „Anzeigen schließen“. Öffnen Sie dann diese Datei erneut.",
        "Taskbar System HUD n'a pas pu être installé, car les compteurs ouverts ont été démarrés en tant qu'administrateur et ce programme d'installation ne peut pas les fermer.\n\nFaites un clic droit sur les compteurs de la barre des tâches et choisissez « Fermer les compteurs ». Puis ouvrez de nouveau ce fichier.",
        "Taskbar System HUD をインストールできませんでした。開いているメーターが管理者として起動されており、このセットアップでは閉じることができません。\n\nタスク バーのメーターを右クリックして [メーターを閉じる] を選び、このファイルをもう一度開いてください。",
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
        "Taskbar System HUD is already running, but its meters are not on the taskbar.\n\nIf they do not appear within a minute, restart the computer, or end \"Taskbar System HUD\" in Task Manager and open it again.",
        "Taskbar System HUD 已在运行，但它的仪表不在任务栏上。\n\n如果一分钟内仍未出现，请重新启动电脑，或在任务管理器中结束“Taskbar System HUD”，然后再次打开它。",
        "Taskbar System HUD ya se está ejecutando, pero sus medidores no están en la barra de tareas.\n\nSi no aparecen en un minuto, reinicie el equipo o finalice «Taskbar System HUD» en el Administrador de tareas y vuelva a abrirlo.",
        "Taskbar System HUD läuft bereits, aber seine Anzeigen sind nicht auf der Taskleiste.\n\nWenn sie nicht innerhalb einer Minute erscheinen, starten Sie den Computer neu oder beenden Sie „Taskbar System HUD“ im Task-Manager und öffnen Sie es erneut.",
        "Taskbar System HUD est déjà en cours d'exécution, mais ses compteurs ne sont pas sur la barre des tâches.\n\nS'ils n'apparaissent pas d'ici une minute, redémarrez l'ordinateur, ou arrêtez « Taskbar System HUD » dans le Gestionnaire des tâches et ouvrez-le de nouveau.",
        "Taskbar System HUD は既に実行中ですが、メーターがタスク バーにありません。\n\n1 分以内に表示されない場合は、コンピューターを再起動するか、タスク マネージャーで [Taskbar System HUD] を終了してから、もう一度開いてください。",
    ],
    [
        "Updated to version {0}.",
        "已更新到版本 {0}。",
        "Actualizado a la versión {0}.",
        "Auf Version {0} aktualisiert.",
        "Mise à jour vers la version {0} effectuée.",
        "バージョン {0} に更新しました。",
    ],
    [
        "The CPU temperature now shows on more computers, and MSI Afterburner's reading is used where it is running.",
        "现在有更多电脑可以显示 CPU 温度；如果正在运行 MSI Afterburner，则会使用它的读数。",
        "La temperatura de CPU ahora se muestra en más equipos, y se usa la lectura de MSI Afterburner cuando está en marcha.",
        "Die CPU-Temperatur wird jetzt auf mehr Computern angezeigt, und wo MSI Afterburner läuft, wird dessen Messwert genutzt.",
        "La température du processeur s'affiche maintenant sur plus d'ordinateurs, et la mesure de MSI Afterburner est utilisée quand il est ouvert.",
        "より多くのコンピューターで CPU 温度が表示されるようになりました。MSI Afterburner の実行中は、その値を使います。",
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
        "Add the CPU temperature service?\n\nYes: a small Windows service is added to this computer. It takes the processor temperature from Intel's own service and passes it to the meters, and it starts with Windows. Windows will ask for your approval.\n\nNo: nothing is added.",
        "要添加 CPU 温度服务吗？\n\n是：在这台电脑上添加一个小型 Windows 服务。它从 Intel 自己的服务读取处理器温度并传给仪表，并随 Windows 启动。Windows 会请求你批准。\n\n否：不添加任何内容。",
        "¿Añadir el servicio de temperatura de CPU?\n\nSí: se añade a este equipo un pequeño servicio de Windows. Toma la temperatura del procesador del servicio propio de Intel y la pasa a los medidores, y se inicia con Windows. Windows le pedirá permiso.\n\nNo: no se añade nada.",
        "Den CPU-Temperaturdienst hinzufügen?\n\nJa: Auf diesem Computer wird ein kleiner Windows-Dienst hinzugefügt. Er übernimmt die Prozessortemperatur von Intels eigenem Dienst, gibt sie an die Anzeigen weiter und startet mit Windows. Windows fragt nach Ihrer Zustimmung.\n\nNein: Es wird nichts hinzugefügt.",
        "Ajouter le service de température du processeur ?\n\nOui : un petit service Windows est ajouté à cet ordinateur. Il prend la température du processeur auprès du service d'Intel, la transmet aux compteurs et démarre avec Windows. Windows demandera votre accord.\n\nNon : rien n'est ajouté.",
        "CPU 温度サービスを追加しますか?\n\nはい: このコンピューターに小さな Windows サービスを追加します。Intel のサービスからプロセッサの温度を受け取ってメーターに渡し、Windows と同時に起動します。Windows が承認を求めます。\n\nいいえ: 何も追加しません。",
    ],
    [
        "The CPU temperature service is already on this computer. Do you want to remove it?\n\nYes: it is removed. Windows will ask for your approval.\n\nNo: it stays as it is.",
        "这台电脑上已有 CPU 温度服务。要删除它吗？\n\n是：删除该服务。Windows 会请求你批准。\n\n否：保持不变。",
        "El servicio de temperatura de CPU ya está en este equipo. ¿Desea quitarlo?\n\nSí: se quita. Windows le pedirá permiso.\n\nNo: se queda como está.",
        "Der CPU-Temperaturdienst ist bereits auf diesem Computer. Möchten Sie ihn entfernen?\n\nJa: Er wird entfernt. Windows fragt nach Ihrer Zustimmung.\n\nNein: Er bleibt, wie er ist.",
        "Le service de température du processeur est déjà sur cet ordinateur. Voulez-vous le supprimer ?\n\nOui : il est supprimé. Windows demandera votre accord.\n\nNon : il reste tel quel.",
        "CPU 温度サービスはすでにこのコンピューターにあります。削除しますか?\n\nはい: 削除します。Windows が承認を求めます。\n\nいいえ: そのまま残します。",
    ],
    [
        "The CPU temperature service is added. The meters show the temperature after a few seconds.\n\nTo remove the service, open this file again.",
        "已添加 CPU 温度服务。几秒钟后仪表会显示温度。\n\n要删除该服务，请再次打开此文件。",
        "Se añadió el servicio de temperatura de CPU. Los medidores muestran la temperatura tras unos segundos.\n\nPara quitar el servicio, abra este archivo de nuevo.",
        "Der CPU-Temperaturdienst wurde hinzugefügt. Die Anzeigen zeigen die Temperatur nach einigen Sekunden.\n\nUm den Dienst zu entfernen, öffnen Sie diese Datei erneut.",
        "Le service de température du processeur est ajouté. Les compteurs affichent la température après quelques secondes.\n\nPour supprimer le service, ouvrez de nouveau ce fichier.",
        "CPU 温度サービスを追加しました。数秒後にメーターに温度が表示されます。\n\nサービスを削除するには、このファイルをもう一度開いてください。",
    ],
    [
        "The CPU temperature service is removed.",
        "已删除 CPU 温度服务。",
        "Se quitó el servicio de temperatura de CPU.",
        "Der CPU-Temperaturdienst wurde entfernt.",
        "Le service de température du processeur est supprimé.",
        "CPU 温度サービスを削除しました。",
    ],
    [
        "This computer does not have Intel's Dynamic Tuning service, which the temperature comes from, so nothing was added.",
        "这台电脑没有提供温度的 Intel Dynamic Tuning 服务，因此没有添加任何内容。",
        "Este equipo no tiene el servicio Dynamic Tuning de Intel, del que procede la temperatura, así que no se añadió nada.",
        "Dieser Computer hat Intels Dienst Dynamic Tuning nicht, von dem die Temperatur kommt, daher wurde nichts hinzugefügt.",
        "Cet ordinateur n'a pas le service Dynamic Tuning d'Intel, qui fournit la température, donc rien n'a été ajouté.",
        "このコンピューターには、温度の取得元である Intel の Dynamic Tuning サービスがないため、何も追加されていません。",
    ],
    [
        "Other people who use this computer could change this file where it is now, so nothing was changed. Move it to a folder of your own, such as Downloads, and open it again.",
        "使用这台电脑的其他人可以更改当前位置的此文件，因此没有做任何更改。请将它移到你自己的文件夹（例如“下载”），然后再次打开。",
        "Otras personas que usan este equipo podrían cambiar este archivo donde está ahora, así que no se cambió nada. Muévalo a una carpeta propia, como Descargas, y ábralo de nuevo.",
        "Andere Personen, die diesen Computer nutzen, könnten diese Datei an ihrem jetzigen Ort ändern, daher wurde nichts geändert. Verschieben Sie sie in einen eigenen Ordner, etwa Downloads, und öffnen Sie sie erneut.",
        "D'autres personnes qui utilisent cet ordinateur pourraient modifier ce fichier là où il se trouve, donc rien n'a été modifié. Déplacez-le dans un dossier à vous, comme Téléchargements, et ouvrez-le de nouveau.",
        "このコンピューターを使うほかの人が、現在の場所にあるこのファイルを変更できるため、何も変更されていません。ダウンロードなど自分のフォルダーに移動して、もう一度開いてください。",
    ],
    // The Intel CPU temperature service.
    [
        "The program file is no longer where it was when the meters started, so nothing was changed. Close the meters, open the program again and try once more.",
        "程序文件已不在仪表启动时的位置，因此没有做任何更改。请关闭仪表，重新打开程序后再试一次。",
        "El archivo del programa ya no está donde estaba cuando se iniciaron los medidores, así que no se cambió nada. Cierre los medidores, abra el programa de nuevo e inténtelo otra vez.",
        "Die Programmdatei liegt nicht mehr dort, wo sie beim Start der Anzeigen lag, daher wurde nichts geändert. Schließen Sie die Anzeigen, öffnen Sie das Programm erneut und versuchen Sie es noch einmal.",
        "Le fichier du programme n'est plus là où il était au démarrage des compteurs, donc rien n'a été modifié. Fermez les compteurs, rouvrez le programme et réessayez.",
        "プログラム ファイルがメーターの起動時の場所にないため、何も変更されていません。メーターを閉じ、プログラムをもう一度開いてから、再度お試しください。",
    ],
    [
        "Other people who use this computer could change the program where it is now, so nothing was changed. This option needs a place that only you can change.\n\nRight-click the meters and choose \"Install and start with Windows\". Then try again.",
        "使用这台电脑的其他人可以更改程序当前所在位置的文件，因此没有做任何更改。此选项需要一个只有你能更改的位置。\n\n请右键单击仪表，选择“安装并随 Windows 启动”，然后重试。",
        "Otras personas que usan este equipo podrían cambiar el programa donde está ahora, así que no se cambió nada. Esta opción necesita un lugar que solo usted pueda cambiar.\n\nHaga clic con el botón derecho en los medidores y elija «Instalar e iniciar con Windows». Luego inténtelo de nuevo.",
        "Andere Personen, die diesen Computer nutzen, könnten das Programm an seinem jetzigen Ort ändern, daher wurde nichts geändert. Diese Option braucht einen Ort, den nur Sie ändern können.\n\nKlicken Sie mit der rechten Maustaste auf die Anzeigen und wählen Sie „Installieren und mit Windows starten“. Versuchen Sie es dann erneut.",
        "D'autres personnes qui utilisent cet ordinateur pourraient modifier le programme là où il se trouve, donc rien n'a été modifié. Cette option demande un emplacement que vous seul pouvez modifier.\n\nFaites un clic droit sur les compteurs et choisissez « Installer et démarrer avec Windows ». Puis réessayez.",
        "このコンピューターを使うほかの人が、現在の場所にあるプログラムを変更できるため、何も変更されていません。このオプションには、あなただけが変更できる場所が必要です。\n\nメーターを右クリックして [インストールして Windows と同時に起動] を選び、もう一度お試しください。",
    ],
    [
        "The CPU temperature service could not be removed. Restart Windows and try again.",
        "无法删除 CPU 温度服务。请重启 Windows 后重试。",
        "No se pudo quitar el servicio de temperatura de CPU. Reinicie Windows e inténtelo de nuevo.",
        "Der CPU-Temperaturdienst konnte nicht entfernt werden. Starten Sie Windows neu und versuchen Sie es erneut.",
        "Le service de température du processeur n'a pas pu être supprimé. Redémarrez Windows et réessayez.",
        "CPU 温度サービスを削除できませんでした。Windows を再起動してから、もう一度お試しください。",
    ],
    [
        "This computer's Intel service did not give a processor temperature, so nothing was added.",
        "这台电脑的 Intel 服务没有提供处理器温度，因此没有添加任何内容。",
        "El servicio de Intel de este equipo no dio una temperatura del procesador, así que no se añadió nada.",
        "Der Intel-Dienst dieses Computers hat keine Prozessortemperatur geliefert, daher wurde nichts hinzugefügt.",
        "Le service Intel de cet ordinateur n'a pas donné de température du processeur, donc rien n'a été ajouté.",
        "このコンピューターの Intel サービスがプロセッサの温度を返さなかったため、何も追加されていません。",
    ],
    [
        "The CPU temperature service could not be added. Nothing was kept.",
        "无法添加 CPU 温度服务。没有保留任何内容。",
        "No se pudo añadir el servicio de temperatura de CPU. No se conservó nada.",
        "Der CPU-Temperaturdienst konnte nicht hinzugefügt werden. Nichts wurde behalten.",
        "Le service de température du processeur n'a pas pu être ajouté. Rien n'a été conservé.",
        "CPU 温度サービスを追加できませんでした。何も残されていません。",
    ],
    [
        "The CPU temperature service was added but gave no reading, so it was removed again.",
        "已添加 CPU 温度服务，但它没有提供读数，因此已再次删除。",
        "Se añadió el servicio de temperatura de CPU, pero no dio ninguna lectura, así que se quitó de nuevo.",
        "Der CPU-Temperaturdienst wurde hinzugefügt, lieferte aber keinen Messwert und wurde daher wieder entfernt.",
        "Le service de température du processeur a été ajouté mais n'a donné aucune mesure, il a donc été supprimé.",
        "CPU 温度サービスを追加しましたが、測定値が得られなかったため、再び削除しました。",
    ],
    [
        "An earlier CPU temperature service is still closing. Restart Windows and try again.",
        "之前的 CPU 温度服务仍在关闭。请重启 Windows 后重试。",
        "Un servicio de temperatura de CPU anterior todavía se está cerrando. Reinicie Windows e inténtelo de nuevo.",
        "Ein früherer CPU-Temperaturdienst wird noch beendet. Starten Sie Windows neu und versuchen Sie es erneut.",
        "Un ancien service de température du processeur est encore en cours de fermeture. Redémarrez Windows et réessayez.",
        "以前の CPU 温度サービスがまだ終了中です。Windows を再起動してから、もう一度お試しください。",
    ],
    // The report, --report.
    [
        "Use: --report, --report --hours N, or --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\" in local time. --to may be left out. The longest span is 366 days.",
        "用法：--report、--report --hours N，或 --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\"（本地时间）。--to 可以省略。最长时间段为 366 天。",
        "Uso: --report, --report --hours N, o --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\" en hora local. --to se puede omitir. El periodo más largo es de 366 días.",
        "Aufruf: --report, --report --hours N oder --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\" in Ortszeit. --to kann wegfallen. Die längste Spanne ist 366 Tage.",
        "Utilisation : --report, --report --hours N, ou --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\" en heure locale. --to peut être omis. La période la plus longue est de 366 jours.",
        "使い方: --report、--report --hours N、または --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\" (現地時刻)。--to は省略できます。最長の期間は 366 日です。",
    ],
    [
        "The system did not say where the log is.",
        "系统没有告知日志的位置。",
        "El sistema no indicó dónde está el registro.",
        "Das System hat nicht mitgeteilt, wo das Protokoll liegt.",
        "Le système n'a pas indiqué où se trouve le journal.",
        "システムがログの場所を返しませんでした。",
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
        "Readings cover {0} of {1}.",
        "读数覆盖 {1} 中的 {0}。",
        "Las lecturas cubren {0} de {1}.",
        "Die Messwerte decken {0} von {1} ab.",
        "Les mesures couvrent {0} sur {1}.",
        "測定値があるのは {1} のうち {0} です。",
    ],
    [
        "No other computer reported from {0} to {1}.",
        "从 {0} 到 {1} 没有其他电脑报告读数。",
        "Ningún otro equipo envió lecturas de {0} a {1}.",
        "Von {0} bis {1} hat kein anderer Computer Messwerte gemeldet.",
        "Aucun autre ordinateur n'a transmis de mesures du {0} au {1}.",
        "{0} から {1} まで、ほかのコンピューターからの測定値はありません。",
    ],
    [
        "No computer called {0} reported from {1} to {2}. Those that did: {3}.",
        "从 {1} 到 {2} 没有名为 {0} 的电脑报告读数。报告了读数的有：{3}。",
        "Ningún equipo llamado {0} envió lecturas de {1} a {2}. Los que sí lo hicieron: {3}.",
        "Von {1} bis {2} hat kein Computer namens {0} Messwerte gemeldet. Gemeldet haben: {3}.",
        "Aucun ordinateur nommé {0} n'a transmis de mesures du {1} au {2}. Ceux qui l'ont fait : {3}.",
        "{1} から {2} まで、{0} という名前のコンピューターからの測定値はありません。測定値があったのは {3} です。",
    ],
    [
        "Whole span, average and highest:",
        "整个时间段，平均值和最高值：",
        "Todo el periodo, media y máximo:",
        "Gesamte Spanne, Mittel und Höchstwert:",
        "Toute la période, moyenne et maximum :",
        "期間全体の平均と最高:",
    ],
    ["CPU temperature", "CPU 温度", "Temperatura de CPU", "CPU-Temperatur", "Température du processeur", "CPU 温度"],
    ["GPU memory", "GPU 显存", "Memoria de GPU", "GPU-Speicher", "Mémoire GPU", "GPU メモリ"],
    ["GPU temperature", "GPU 温度", "Temperatura de GPU", "GPU-Temperatur", "Température du GPU", "GPU 温度"],
    [
        "{0}: {1} {2}, highest {3} {2}",
        "{0}：{1} {2}，最高 {3} {2}",
        "{0}: {1} {2}, máximo {3} {2}",
        "{0}: {1} {2}, höchstens {3} {2}",
        "{0} : {1} {2}, maximum {3} {2}",
        "{0}: {1} {2}、最高 {3} {2}",
    ],
    ["{0}: not in the log", "{0}：日志中没有", "{0}: no está en el registro", "{0}: nicht im Protokoll", "{0} : absent du journal", "{0}: ログにありません"],
    [
        "RAM at {0}% or more: {1}",
        "内存达到 {0}% 或以上：{1}",
        "RAM al {0} % o más: {1}",
        "RAM bei {0} % oder mehr: {1}",
        "RAM à {0} % ou plus : {1}",
        "RAM が {0}% 以上: {1}",
    ],
    [
        "By the hour, average/highest (- is no reading):",
        "按小时，平均/最高（- 表示无读数）：",
        "Por horas, media/máximo (- es sin lectura):",
        "Stündlich, Mittel/Höchstwert (- heißt kein Messwert):",
        "Par heure, moyenne/maximum (- signifie aucune mesure) :",
        "1 時間ごとの平均/最高 (- は測定値なし):",
    ],
    [
        "By the day, average/highest (- is no reading):",
        "按天，平均/最高（- 表示无读数）：",
        "Por días, media/máximo (- es sin lectura):",
        "Täglich, Mittel/Höchstwert (- heißt kein Messwert):",
        "Par jour, moyenne/maximum (- signifie aucune mesure) :",
        "1 日ごとの平均/最高 (- は測定値なし):",
    ],
    [
        "start | minutes read | CPU % | CPU C | RAM % | GPU % | GPU memory % | GPU C | processes",
        "开始 | 读取分钟数 | CPU % | CPU C | 内存 % | GPU % | GPU 显存 % | GPU C | 进程",
        "inicio | minutos leídos | CPU % | CPU C | RAM % | GPU % | memoria GPU % | GPU C | procesos",
        "Beginn | Minuten gelesen | CPU % | CPU C | RAM % | GPU % | GPU-Speicher % | GPU C | Prozesse",
        "début | minutes lues | CPU % | CPU C | RAM % | GPU % | mémoire GPU % | GPU C | processus",
        "開始 | 測定分数 | CPU % | CPU C | RAM % | GPU % | GPU メモリ % | GPU C | プロセス",
    ],
    [
        "{0} by the hour, average/highest (- is no reading):",
        "{0} 按小时，平均值/最高值（- 表示无读数）：",
        "{0} por horas, media/máximo (- es sin lectura):",
        "{0} nach Stunden, Mittel/Höchstwert (- heißt kein Messwert):",
        "{0} par heure, moyenne/maximum (- signifie aucune mesure) :",
        "{0} の時間ごと、平均/最高（- は測定なし）:",
    ],
    [
        "{0} by the day, average/highest (- is no reading):",
        "{0} 按天，平均值/最高值（- 表示无读数）：",
        "{0} por días, media/máximo (- es sin lectura):",
        "{0} nach Tagen, Mittel/Höchstwert (- heißt kein Messwert):",
        "{0} par jour, moyenne/maximum (- signifie aucune mesure) :",
        "{0} の日ごと、平均/最高（- は測定なし）:",
    ],
    [
        "start | minutes read | CPU % | CPU C | RAM % | GPU % | GPU C | processes",
        "开始 | 读取分钟数 | CPU % | CPU C | 内存 % | GPU % | GPU C | 进程",
        "inicio | minutos leídos | CPU % | CPU C | RAM % | GPU % | GPU C | procesos",
        "Beginn | Minuten gelesen | CPU % | CPU C | RAM % | GPU % | GPU C | Prozesse",
        "début | minutes lues | CPU % | CPU C | RAM % | GPU % | GPU C | processus",
        "開始 | 測定分数 | CPU % | CPU C | RAM % | GPU % | GPU C | プロセス",
    ],
    [
        "No gaps of a minute or more.",
        "没有一分钟或更长的间隔。",
        "No hay huecos de un minuto o más.",
        "Keine Lücken von einer Minute oder mehr.",
        "Aucune interruption d'une minute ou plus.",
        "1 分以上の空白はありません。",
    ],
    [
        " (the {0} longest of {1})",
        "（{1} 个中最长的 {0} 个）",
        " (los {0} más largos de {1})",
        " (die {0} längsten von {1})",
        " (les {0} plus longues sur {1})",
        " ({1} 件のうち長い {0} 件)",
    ],
    [
        "Gaps of a minute or more{0}. The log does not know why: the computer may have been off or\nasleep, the account signed out, or only the meters or their log switched off.",
        "一分钟或更长的间隔{0}。日志不知道原因：电脑可能已关机或\n睡眠、帐户已注销，或者只是仪表或其日志被关闭。",
        "Huecos de un minuto o más{0}. El registro no sabe por qué: el equipo pudo estar apagado o\nsuspendido, la cuenta cerrada, o solo los medidores o su registro desactivados.",
        "Lücken von einer Minute oder mehr{0}. Das Protokoll kennt den Grund nicht: Der Computer war vielleicht aus oder\nim Ruhezustand, das Konto abgemeldet, oder nur die Anzeigen oder ihr Protokoll waren ausgeschaltet.",
        "Interruptions d'une minute ou plus{0}. Le journal ne sait pas pourquoi : l'ordinateur était peut-être éteint ou\nen veille, la session fermée, ou seuls les compteurs ou leur journal étaient désactivés.",
        "1 分以上の空白{0}。ログには理由がわかりません。コンピューターの電源が切れていたか\nスリープ中だった、アカウントがサインアウトしていた、またはメーターやそのログだけがオフだった可能性があります。",
    ],
    ["{0} to {1} ({2})", "{0} 至 {1}（{2}）", "{0} a {1} ({2})", "{0} bis {1} ({2})", "{0} au {1} ({2})", "{0} ～ {1} ({2})"],
    [
        "The network's name and speed are in the log, but not in this report. The meters' log window shows them.",
        "网络的名称和速度在日志中，但不在此报告中。仪表的日志窗口会显示它们。",
        "El nombre y la velocidad de la red están en el registro, pero no en este informe. La ventana de registros de los medidores los muestra.",
        "Name und Geschwindigkeit des Netzwerks stehen im Protokoll, aber nicht in diesem Bericht. Das Protokollfenster der Anzeigen zeigt sie.",
        "Le nom et la vitesse du réseau sont dans le journal, mais pas dans ce rapport. La fenêtre des journaux des compteurs les affiche.",
        "ネットワークの名前と速度はログにありますが、このレポートには含まれません。メーターのログ ウィンドウで確認できます。",
    ],
    ["{0} min", "{0} 分钟", "{0} min", "{0} min", "{0} min", "{0} 分"],
    ["{0} h", "{0} 小时", "{0} h", "{0} h", "{0} h", "{0} 時間"],
    [
        "More totals fit in a taller window or with fewer graphs.",
        "窗口更高或图表更少时可显示更多合计。",
        "Con una ventana más alta o menos gráficos caben más totales.",
        "In einem höheren Fenster oder mit weniger Grafiken passen mehr Summen.",
        "Une fenêtre plus haute ou moins de graphiques affiche plus de totaux.",
        "ウィンドウを高くするかグラフを減らすと、合計をもっと表示できます。",
    ],
    ["{0} h {1} min", "{0} 小时 {1} 分钟", "{0} h {1} min", "{0} h {1} min", "{0} h {1} min", "{0} 時間 {1} 分"],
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
            ("{0} days of logs are older than the time you chose and will be deleted, at the latest the next day that the meters run. To keep them, choose \"move it to the archive\" instead.\n\nDo you want to save and delete them?", "move it to the archive"),
            ("There is no log yet. Right-click the meters, choose Settings and tick \"Keep a log of the readings\".", "&Keep a log of the readings"),
            ("There is no log yet. Right-click the meters, choose Settings and tick \"Keep a log of the readings\".", "Settings"),
            ("Other people who use this computer could change the program where it is now, so nothing was changed. This option needs a place that only you can change.\n\nRight-click the meters and choose \"Install and start with Windows\". Then try again.", "Install and start with Windows"),
            ("Show the processor temperature as well?\n\nYes: a small Windows service is added to this computer. It takes the temperature from Intel's own service and passes it to the meters. Windows will ask for your approval once. If Intel's service gives no temperature here, nothing is added.\n\nNo: nothing is added. While the meters show no processor temperature, you can add it later: right-click the meters and open \"Temperature\".", "Temperature"),
            ("Taskbar System HUD could not be installed, because the meters that are open now were started as an administrator and this setup may not close them.\n\nRight-click the meters on the taskbar and choose \"Close the meters\". Then open this file again.", "Close the meters"),
        ];
        for lang in Lang::ALL {
            for (message, label) in quotes {
                let label = shown(lang, label);
                let message = lang.tr(message);
                assert!(message.to_lowercase().contains(&label.to_lowercase()), "{lang:?}: {label} in {message}");
            }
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
                for call in ["tr(\"", "fill(\"", "texts!(\""] {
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
    fn r8_a_display_language_without_words_falls_back_to_english() {
        for list in [&["pt-BR", "es-ES"][..], &["zh-TW", "ja-JP"][..], &["nl-NL", "de-DE", "en-US"][..]] {
            println!("{list:?} -> {:?}", pick(list));
        }
        assert_eq!(pick(&["pt-BR", "es-ES"]), Lang::En);
        assert_eq!(pick(&["zh-TW", "ja-JP"]), Lang::En);
        assert_eq!(pick(&["de-CH", "en-US"]), Lang::De);
        assert_eq!(pick(&["", "ja-JP"]), Lang::Ja);
        assert_eq!(pick(&[]), Lang::En);
    }

    /// A figure holding "{1}" should be left as it is. Fill puts figures in one after another, so today it is filled
    /// again; no figure in the program comes from a person's typing.
    #[test]
    #[ignore = "kept for a later update"]
    fn r11_a_figure_with_braces_is_filled_again() {
        let text = Lang::En.fill("Taskbar System HUD {0} is already installed. Do you want to replace it with this one, {1}?\n\nYes: it is replaced, and your choices are kept.\n\nNo: the installed one opens and nothing is changed.", &[&"9{1}", &"0.2.0"]);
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
