//! # text - utilitarios de texto (puros)

/// Troca letras acentuadas por equivalentes simples (`ç` -> `c`, `ã` -> `a`...).
///
/// Serve de plano B quando a fonte do jogo nao tem acentos e mostra quadradinhos
/// (opcao `ascii_text=1` do `.ini`). Qualquer outro caractere nao-ASCII vira `?`.
///
/// ```
/// use brickhud::text::strip_accents;
/// assert_eq!(strip_accents("Configurações — ação"), "Configuracoes - acao");
/// ```
pub fn strip_accents(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'A',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'É' | 'È' | 'Ê' | 'Ë' => 'E',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'O',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
            'ç' => 'c',
            'Ç' => 'C',
            'ñ' => 'n',
            'Ñ' => 'N',
            '—' | '–' => '-',
            '“' | '”' => '"',
            '‘' | '’' => '\'',
            '°' => 'o',
            c if c.is_ascii() => c,
            _ => '?',
        })
        .collect()
}

/// Escolhe um nome da lista: primeiro o igual (sem diferenciar maiusculas), depois o que **contem** `want`.
/// `want` vazio devolve `None`. Usado para escolher a fonte do jogo pelo nome.
///
/// ```
/// use brickhud::text::pick_name;
/// let n = ["RobotoDistanceField", "Roboto", "UIFont"];
/// assert_eq!(pick_name(&n, "roboto"), Some(1));      // o igual vence o que so contem
/// assert_eq!(pick_name(&n, "distance"), Some(0));
/// assert_eq!(pick_name(&n, ""), None);
/// ```
pub fn pick_name<S: AsRef<str>>(names: &[S], want: &str) -> Option<usize> {
    let want = want.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    names.iter().position(|n| n.as_ref().to_lowercase() == want).or_else(|| names.iter().position(|n| n.as_ref().to_lowercase().contains(&want)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_name_prefers_exact_match() {
        let n = ["RobotoDistanceField", "Roboto", "RobotoOffline"];
        assert_eq!(pick_name(&n, "Roboto"), Some(1));
        assert_eq!(pick_name(&n, "offline"), Some(2));
        assert_eq!(pick_name(&n, "nada"), None);
        assert_eq!(pick_name::<&str>(&[], "x"), None);
    }

    #[test]
    fn accents_are_stripped() {
        assert_eq!(strip_accents("Aparência"), "Aparencia");
        assert_eq!(strip_accents("Ligado ÇÃO"), "Ligado CAO");
        assert_eq!(strip_accents("plain"), "plain");
        assert_eq!(strip_accents("日"), "?");
    }
}
