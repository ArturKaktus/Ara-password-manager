//! Генератор паролей и оценка их стойкости.
//!
//! Генерация использует только CSPRNG (`rand::rng()` - системный источник
//! энтропии), никаких «псевдослучайных» последовательностей от времени.
//!
//! Оценка стойкости - упрощённая, но честная модель: энтропия пула символов
//! умножается на длину, плюс проверка наличия классов символов. Этого
//! достаточно для UI-подсказки «слабый/средний/надёжный».

use rand::RngCore;

use crate::error::CoreError;

pub const MIN_LENGTH: usize = 4;
pub const MAX_LENGTH: usize = 128;

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*()-_=+[]{}<>?";

/// Символы, которые легко спутать при вводе - исключаем по флагу опций.
const AMBIGUOUS: &str = "0O1lI|`'\";:,.";

/// Параметры генерации.
#[derive(Debug, Clone)]
pub struct GeneratorOptions {
    pub length: usize,
    pub lower: bool,
    pub upper: bool,
    pub digits: bool,
    pub symbols: bool,
    pub exclude_ambiguous: bool,
}

impl Default for GeneratorOptions {
    fn default() -> Self {
        Self {
            length: 16,
            lower: true,
            upper: true,
            digits: true,
            symbols: true,
            exclude_ambiguous: true,
        }
    }
}

/// Вердикт стойкости для UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Weak,
    Medium,
    Strong,
}

impl Verdict {
    /// Стабильная строковая форма для передачи по RPC и отображения в UI.
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Weak => "Weak",
            Verdict::Medium => "Medium",
            Verdict::Strong => "Strong",
        }
    }
}

/// Отчёт о стойкости пароля.
#[derive(Debug, Clone)]
pub struct StrengthReport {
    pub length: usize,
    pub entropy_bits: f64,
    pub has_lower: bool,
    pub has_upper: bool,
    pub has_digit: bool,
    pub has_symbol: bool,
    pub verdict: Verdict,
}

/// Генерирует пароль по опциям.
///
/// Гарантии:
/// - из каждого выбранного класса символов попадает хотя бы один символ
///   (принудительная подстановка в случайную позицию + перемешивание);
/// - все символы выбираются из CSPRNG.
pub fn generate(options: &GeneratorOptions) -> Result<String, CoreError> {
    if !(MIN_LENGTH..=MAX_LENGTH).contains(&options.length) {
        return Err(CoreError::InvalidInput(format!(
            "length must be in {MIN_LENGTH}..={MAX_LENGTH}"
        )));
    }
    if !options.lower && !options.upper && !options.digits && !options.symbols {
        return Err(CoreError::InvalidInput(
            "at least one character class must be enabled".into(),
        ));
    }

    let pool = build_pool(options);
    if pool.is_empty() {
        return Err(CoreError::InvalidInput("empty character pool".into()));
    }
    let pool_chars: Vec<char> = pool.chars().collect();

    let mut rng = rand::rng();

    // 1. Готовим «ячейки» и случайный порядок их заполнения (Фишер–Йетс
    // по позициям): гарантированные символы лягут в разные, unpredictable
    // позиции, поэтому отдельное перемешивание строки не нужно.
    let mut slots: Vec<Option<char>> = vec![None; options.length];
    let mut order: Vec<usize> = (0..options.length).collect();
    for i in (1..order.len()).rev() {
        let j = (rng.next_u32() as usize) % (i + 1);
        order.swap(i, j);
    }

    // 2. Гарантируем по одному символу из каждого выбранного класса
    // (каждый класс получает свою позицию - перезаписи невозможны).
    let classes: &[(&str, bool)] = &[
        (LOWER, options.lower),
        (UPPER, options.upper),
        (DIGITS, options.digits),
        (SYMBOLS, options.symbols),
    ];
    for (class, enabled) in classes.iter().copied() {
        if !enabled {
            continue;
        }
        let class_chars: Vec<char> = class
            .chars()
            .filter(|c| !options.exclude_ambiguous || !AMBIGUOUS.contains(*c))
            .collect();
        if class_chars.is_empty() {
            continue;
        }
        // length >= 4 и классов не больше четырёх - позиция всегда есть.
        if let Some(pos) = order.pop() {
            slots[pos] = Some(pick_char(&class_chars, &mut rng));
        }
    }

    // 3. Оставшиеся ячейки заполняем из общего пула.
    let mut chars: Vec<char> = Vec::with_capacity(options.length);
    for slot in slots {
        chars.push(slot.unwrap_or_else(|| pick_char(&pool_chars, &mut rng)));
    }

    Ok(chars.into_iter().collect())
}

/// Собирает пул символов по флагам (с учётом исключения неоднозначных).
fn build_pool(options: &GeneratorOptions) -> String {
    let mut pool = String::new();
    for (class, enabled) in [
        (LOWER, options.lower),
        (UPPER, options.upper),
        (DIGITS, options.digits),
        (SYMBOLS, options.symbols),
    ] {
        if !enabled {
            continue;
        }
        for c in class.chars() {
            if options.exclude_ambiguous && AMBIGUOUS.contains(c) {
                continue;
            }
            pool.push(c);
        }
    }
    pool
}

/// Случайный символ из списка.
///
/// Берём `next_u32() % len`: смещение (bias) от модульной арифметики
/// пренебрежимо мало для пулов размером в десятки символов (менее 1e-8 на
/// выборку) и не влияет на практическую стойкость паролей.
fn pick_char(pool: &[char], rng: &mut impl RngCore) -> char {
    if pool.is_empty() {
        return ' ';
    }
    let idx = (rng.next_u32() as usize) % pool.len();
    pool[idx]
}

/// Оценивает стойкость пароля.
pub fn strength(password: &str) -> StrengthReport {
    let chars: Vec<char> = password.chars().collect();
    let has_lower = chars.iter().any(|c| c.is_ascii_lowercase());
    let has_upper = chars.iter().any(|c| c.is_ascii_uppercase());
    let has_digit = chars.iter().any(|c| c.is_ascii_digit());
    let has_symbol = chars
        .iter()
        .any(|c| !c.is_ascii_alphanumeric());

    // Пул: то же, что использует генератор по умолчанию.
    let mut pool_size = 0usize;
    if has_lower {
        pool_size += LOWER.chars().count();
    }
    if has_upper {
        pool_size += UPPER.chars().count();
    }
    if has_digit {
        pool_size += DIGITS.chars().count();
    }
    if has_symbol {
        pool_size += SYMBOLS.chars().count();
    }
    if pool_size == 0 {
        pool_size = 1;
    }

    let entropy_bits = chars.len() as f64 * (pool_size as f64).log2();
    let verdict = if entropy_bits < 45.0 {
        Verdict::Weak
    } else if entropy_bits < 80.0 {
        Verdict::Medium
    } else {
        Verdict::Strong
    };

    StrengthReport {
        length: chars.len(),
        entropy_bits,
        has_lower,
        has_upper,
        has_digit,
        has_symbol,
        verdict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_password_respects_options() {
        let opts = GeneratorOptions {
            length: 20,
            lower: true,
            upper: false,
            digits: false,
            symbols: false,
            exclude_ambiguous: true,
        };
        let password = generate(&opts).unwrap();
        assert_eq!(password.chars().count(), 20);
        assert!(password.chars().all(|c| LOWER.contains(c)));
    }

    #[test]
    fn every_selected_class_is_present() {
        let opts = GeneratorOptions {
            length: 8,
            lower: true,
            upper: true,
            digits: true,
            symbols: true,
            exclude_ambiguous: false,
        };
        for _ in 0..20 {
            let password = generate(&opts).unwrap();
            assert!(password.chars().any(|c| c.is_ascii_lowercase()));
            assert!(password.chars().any(|c| c.is_ascii_uppercase()));
            assert!(password.chars().any(|c| c.is_ascii_digit()));
            assert!(password.chars().any(|c| SYMBOLS.contains(c)));
        }
    }

    #[test]
    fn invalid_options_are_rejected() {
        assert!(generate(&GeneratorOptions { length: 2, ..Default::default() }).is_err());
        assert!(
            generate(&GeneratorOptions {
                lower: false,
                upper: false,
                digits: false,
                symbols: false,
                ..Default::default()
            })
            .is_err()
        );
    }

    #[test]
    fn strength_classifies() {
        assert_eq!(strength("abc").verdict, Verdict::Weak);
        assert_eq!(strength("Tr0ub4dor&3xK9!").verdict, Verdict::Strong);
    }
}
