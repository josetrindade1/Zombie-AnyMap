//! # ini - arquivo de configuracao que **preserva comentarios**
//!
//! Formato simples, editavel a mao:
//!
//! ```text
//! ; comentario (tambem vale #)
//! chave=valor
//! ```
//!
//! Diferente de um "ler tudo e gravar tudo", [`Ini`] guarda o arquivo **linha por linha**.
//! Ao salvar, troca so o valor das chaves que mudaram; comentarios, linhas em branco e a
//! ordem ficam como estavam. Chaves novas vao para o fim (com um comentario opcional acima).
//! Chave desconhecida ou valor invalido nunca da erro: o programa cai no valor padrao.

use std::fs;
use std::io;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
enum Line {
    /// Comentario, linha em branco ou qualquer coisa que nao seja `chave=valor`.
    Raw(String),
    Pair { key: String, value: String },
}

/// Um arquivo `.ini` na memoria.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ini {
    lines: Vec<Line>,
}

impl Ini {
    pub fn new() -> Ini {
        Ini { lines: Vec::new() }
    }

    /// Interpreta o texto de um arquivo.
    pub fn parse(text: &str) -> Ini {
        let mut lines = Vec::new();
        for raw in text.lines() {
            let t = raw.trim();
            if t.is_empty() || t.starts_with(';') || t.starts_with('#') {
                lines.push(Line::Raw(raw.to_string()));
            } else if let Some((k, v)) = t.split_once('=') {
                lines.push(Line::Pair { key: k.trim().to_string(), value: v.trim().to_string() });
            } else {
                lines.push(Line::Raw(raw.to_string()));
            }
        }
        Ini { lines }
    }

    /// Le um arquivo. Se nao existir (ou falhar), devolve um `Ini` vazio.
    pub fn load(path: &Path) -> Ini {
        match fs::read_to_string(path) {
            Ok(t) => Ini::parse(&t),
            Err(_) => Ini::new(),
        }
    }

    /// O arquivo existe e pode ser lido?
    pub fn exists(path: &Path) -> bool {
        path.is_file()
    }

    /// Texto completo do arquivo.
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for l in &self.lines {
            match l {
                Line::Raw(r) => s.push_str(r),
                Line::Pair { key, value } => {
                    s.push_str(key);
                    s.push('=');
                    s.push_str(value);
                }
            }
            s.push('\n');
        }
        s
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                fs::create_dir_all(dir)?;
            }
        }
        fs::write(path, self.to_text())
    }

    /// Valor bruto de uma chave (a ultima ocorrencia vence).
    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().rev().find_map(|l| match l {
            Line::Pair { key: k, value } if k == key => Some(value.as_str()),
            _ => None,
        })
    }

    /// Define o valor. Se a chave ja existe, troca no lugar; senao acrescenta no fim.
    pub fn set(&mut self, key: &str, value: &str) {
        for l in self.lines.iter_mut() {
            if let Line::Pair { key: k, value: v } = l {
                if k == key {
                    *v = value.to_string();
                    return;
                }
            }
        }
        self.lines.push(Line::Pair { key: key.to_string(), value: value.to_string() });
    }

    /// Como [`Ini::set`], mas se a chave for **nova** escreve antes dela uma linha de comentario
    /// (e uma linha em branco para separar). Assim o arquivo criado na primeira execucao ja
    /// explica cada opcao.
    pub fn set_doc(&mut self, key: &str, value: &str, comment: &str) {
        if self.has(key) {
            self.set(key, value);
            return;
        }
        if !self.lines.is_empty() {
            self.lines.push(Line::Raw(String::new()));
        }
        for c in comment.lines() {
            self.lines.push(Line::Raw(format!("; {}", c)));
        }
        self.set(key, value);
    }

    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Acrescenta um comentario/linha crua (cabecalho do arquivo, por exemplo).
    pub fn push_comment(&mut self, text: &str) {
        for c in text.lines() {
            self.lines.push(Line::Raw(format!("; {}", c)));
        }
    }

    // ------------------------------------------------------------ leitura tipada

    /// `1`, `true`, `sim`, `on`, `yes` = verdadeiro; `0`, `false`, `nao`, `off`, `no` = falso;
    /// ausente ou ilegivel = `default`.
    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        match self.get(key).map(|v| v.to_ascii_lowercase()) {
            Some(v) if matches!(v.as_str(), "1" | "true" | "sim" | "on" | "yes") => true,
            Some(v) if matches!(v.as_str(), "0" | "false" | "nao" | "não" | "off" | "no") => false,
            _ => default,
        }
    }

    pub fn get_f32(&self, key: &str, default: f32) -> f32 {
        self.get(key).and_then(|v| v.replace(',', ".").parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(default)
    }

    pub fn get_i32(&self, key: &str, default: i32) -> i32 {
        self.get(key).and_then(|v| v.parse::<i32>().ok()).unwrap_or(default)
    }

    pub fn get_u32(&self, key: &str, default: u32) -> u32 {
        self.get(key).and_then(|v| v.parse::<u32>().ok()).unwrap_or(default)
    }

    pub fn get_string(&self, key: &str, default: &str) -> String {
        self.get(key).map(|s| s.to_string()).unwrap_or_else(|| default.to_string())
    }

    // ------------------------------------------------------------ escrita tipada

    pub fn set_bool(&mut self, key: &str, v: bool) {
        self.set(key, if v { "1" } else { "0" });
    }

    pub fn set_f32(&mut self, key: &str, v: f32) {
        self.set(key, &format!("{}", v));
    }

    pub fn set_i32(&mut self, key: &str, v: i32) {
        self.set(key, &v.to_string());
    }

    pub fn set_u32(&mut self, key: &str, v: u32) {
        self.set(key, &v.to_string());
    }

    /// Nomes de todas as chaves, na ordem do arquivo.
    pub fn keys(&self) -> Vec<&str> {
        self.lines
            .iter()
            .filter_map(|l| match l {
                Line::Pair { key, .. } => Some(key.as_str()),
                _ => None,
            })
            .collect()
    }
}

/// Tecla "amigavel" <-> codigo virtual do Windows. Aceita `F1`..`F12`, uma letra ou numero
/// (`K`, `7`), ou um numero decimal / `0x..` entre 1 e 255.
pub fn parse_vk(v: &str) -> Option<u32> {
    let t = v.trim().to_ascii_uppercase();
    if let Some(n) = t.strip_prefix('F') {
        if let Ok(n) = n.parse::<u32>() {
            if (1..=12).contains(&n) {
                return Some(0x70 + n - 1);
            }
        }
    }
    if t.len() == 1 {
        let ch = t.as_bytes()[0];
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            return Some(ch as u32);
        }
    }
    if let Some(hex) = t.strip_prefix("0X") {
        return u32::from_str_radix(hex, 16).ok().filter(|k| *k > 0 && *k < 256);
    }
    t.parse::<u32>().ok().filter(|k| *k > 0 && *k < 256)
}

/// O inverso de [`parse_vk`].
pub fn vk_name(k: u32) -> String {
    if (0x70..=0x7B).contains(&k) {
        format!("F{}", k - 0x70 + 1)
    } else if (0x30..=0x39).contains(&k) || (0x41..=0x5A).contains(&k) {
        (k as u8 as char).to_string()
    } else {
        k.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_preserves_comments_and_order() {
        let src = "; topo\n\nscale=1.0\n# outro\nopacity = 90\n";
        let mut ini = Ini::parse(src);
        assert_eq!(ini.get_f32("scale", 0.0), 1.0);
        ini.set("opacity", "75");
        ini.set("novo", "x");
        assert_eq!(ini.to_text(), "; topo\n\nscale=1.0\n# outro\nopacity=75\nnovo=x\n");
    }

    #[test]
    fn typed_getters_fall_back_to_defaults() {
        let ini = Ini::parse("a=sim\nb=nao\nc=abc\nd=2,5\n");
        assert!(ini.get_bool("a", false));
        assert!(!ini.get_bool("b", true));
        assert!(ini.get_bool("c", true));
        assert_eq!(ini.get_f32("d", 0.0), 2.5); // virgula decimal (pt-BR) aceita
        assert_eq!(ini.get_i32("c", 7), 7);
        assert_eq!(ini.get_string("zzz", "pad"), "pad");
    }

    #[test]
    fn set_doc_writes_comment_only_for_new_keys() {
        let mut ini = Ini::new();
        ini.set_doc("scale", "1", "tamanho do HUD\n(1.0 = normal)");
        ini.set_doc("scale", "2", "outro comentario");
        let t = ini.to_text();
        assert!(t.contains("; tamanho do HUD\n; (1.0 = normal)\nscale=2\n"));
        assert!(!t.contains("outro comentario"));
    }

    #[test]
    fn last_duplicate_wins() {
        let ini = Ini::parse("a=1\na=2\n");
        assert_eq!(ini.get_i32("a", 0), 2);
    }

    #[test]
    fn save_and_load_file() {
        let dir = std::env::temp_dir().join(format!("brickhud_ini_{}", std::process::id()));
        let path = dir.join("sub").join("t.ini");
        let mut ini = Ini::new();
        ini.set_bool("x", true);
        ini.save(&path).unwrap();
        assert!(Ini::exists(&path));
        assert!(Ini::load(&path).get_bool("x", false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vk_names() {
        assert_eq!(parse_vk("F6"), Some(0x75));
        assert_eq!(parse_vk("k"), Some(b'K' as u32));
        assert_eq!(parse_vk("0x75"), Some(0x75));
        assert_eq!(parse_vk("F13"), None);
        assert_eq!(parse_vk("0"), Some(b'0' as u32));
        assert_eq!(vk_name(0x75), "F6");
        assert_eq!(vk_name(b'K' as u32), "K");
        assert_eq!(vk_name(0x20), "32");
    }
}
