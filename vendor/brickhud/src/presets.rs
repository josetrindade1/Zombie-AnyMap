//! # presets - salvar, carregar e apagar configuracoes com nome
//!
//! Igual a barra de baixo do menu do jogo: **Nome do preset** (vazio = padrao), **Salvar**,
//! **Carregar**, **Apagar** e **Restaurar padrao**.
//!
//! * Nome **vazio** = o preset padrao = o `.ini` principal do mod (lido ao abrir o jogo).
//! * Nome preenchido = um arquivo `<pasta_do_mod>/<mod>_presets/<nome>.ini`.
//!
//! Nomes aceitam letras, numeros, espaco, `-` e `_` (ate 32 caracteres). Qualquer outra coisa
//! e descartada, o que tambem impede caminhos como `..\..\x` de escaparem da pasta.

use crate::ini::Ini;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Tamanho maximo do nome de um preset.
pub const MAX_NAME: usize = 32;

/// Deixa so os caracteres permitidos e apara espacos. Devolve `None` se sobrar nada.
///
/// ```
/// use brickhud::presets::sanitize_name;
/// assert_eq!(sanitize_name("  Meu Preset!! "), Some("Meu Preset".to_string()));
/// assert_eq!(sanitize_name("../../x"), Some("x".to_string()));
/// assert_eq!(sanitize_name("???"), None);
/// ```
pub fn sanitize_name(raw: &str) -> Option<String> {
    let s: String = raw.chars().filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-' || *c == '_').take(MAX_NAME).collect();
    let s = s.trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// O que a barra de presets pediu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresetAction {
    Save(String),
    Load(String),
    Delete(String),
    ResetDefaults,
}

/// Pasta de presets + o arquivo padrao.
#[derive(Clone, Debug)]
pub struct PresetStore {
    /// O `.ini` principal (o "preset padrao").
    pub default_file: PathBuf,
    /// Pasta dos presets com nome.
    pub dir: PathBuf,
}

impl PresetStore {
    pub fn new(default_file: PathBuf, dir: PathBuf) -> PresetStore {
        PresetStore { default_file, dir }
    }

    /// Caminho do arquivo de um preset. Nome vazio = padrao. `None` se o nome for invalido.
    pub fn path_of(&self, name: &str) -> Option<PathBuf> {
        if name.trim().is_empty() {
            return Some(self.default_file.clone());
        }
        sanitize_name(name).map(|n| self.dir.join(format!("{}.ini", n)))
    }

    /// Nomes dos presets existentes, em ordem alfabetica (sem o padrao).
    pub fn list(&self) -> Vec<String> {
        let mut v: Vec<String> = match fs::read_dir(&self.dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .filter_map(|e| {
                    let p = e.path();
                    if p.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("ini")).unwrap_or(false) {
                        p.file_stem().and_then(|s| s.to_str()).map(|s| s.to_string())
                    } else {
                        None
                    }
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        v.sort_by_key(|s| s.to_lowercase());
        v
    }

    pub fn save(&self, name: &str, ini: &Ini) -> io::Result<PathBuf> {
        let p = self.path_of(name).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "nome invalido"))?;
        ini.save(&p)?;
        Ok(p)
    }

    /// `None` se o preset nao existe (ou o nome e invalido).
    pub fn load(&self, name: &str) -> Option<Ini> {
        let p = self.path_of(name)?;
        if Ini::exists(&p) {
            Some(Ini::load(&p))
        } else {
            None
        }
    }

    /// Apaga um preset com nome. O padrao nao pode ser apagado por aqui.
    pub fn delete(&self, name: &str) -> io::Result<()> {
        if name.trim().is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "o preset padrao nao pode ser apagado"));
        }
        let p = self.path_of(name).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "nome invalido"))?;
        fs::remove_file(p)
    }
}

/// So para os testes e docs: a pasta existe?
pub fn dir_exists(p: &Path) -> bool {
    p.is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(tag: &str) -> (PresetStore, PathBuf) {
        let root = std::env::temp_dir().join(format!("brickhud_presets_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&root);
        (PresetStore::new(root.join("main.ini"), root.join("presets")), root)
    }

    #[test]
    fn names_are_sanitized() {
        assert_eq!(sanitize_name("a/b\\c"), Some("abc".into()));
        assert_eq!(sanitize_name(&"x".repeat(100)).unwrap().len(), MAX_NAME);
        assert_eq!(sanitize_name("   "), None);
    }

    #[test]
    fn blank_name_is_default_file() {
        let (s, _) = store("blank");
        assert_eq!(s.path_of("").unwrap(), s.default_file);
        assert_eq!(s.path_of("  ").unwrap(), s.default_file);
        assert!(s.path_of("???").is_none());
    }

    #[test]
    fn save_list_load_delete() {
        let (s, root) = store("crud");
        let mut ini = Ini::new();
        ini.set("scale", "1.5");
        s.save("Beta", &ini).unwrap();
        s.save("alfa", &ini).unwrap();
        s.save("", &ini).unwrap(); // padrao: nao aparece na lista
        assert_eq!(s.list(), vec!["alfa".to_string(), "Beta".to_string()]);
        assert_eq!(s.load("Beta").unwrap().get_f32("scale", 0.0), 1.5);
        assert!(s.load("nao existe").is_none());
        s.delete("Beta").unwrap();
        assert_eq!(s.list(), vec!["alfa".to_string()]);
        assert!(s.delete("").is_err());
        assert!(s.delete("Beta").is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn path_traversal_cannot_escape_dir() {
        let (s, _) = store("trav");
        let p = s.path_of("../../evil").unwrap();
        assert!(p.starts_with(&s.dir));
        assert_eq!(p.file_name().unwrap(), "evil.ini");
    }
}
