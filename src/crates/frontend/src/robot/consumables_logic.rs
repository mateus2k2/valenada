//! Consumables without the browser: what a row of the list says
//! (`robot/Consumables.tsx`) and the help text.

use crate::api::types::{ConsumableMeta, ConsumableState};
use crate::util::format::{consumable_name, seconds_to_humans};

/// What one row of the consumables list shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ConsumableRow {
    pub name: String,
    /// "Remaining: 0d 05h 30m", "Remaining: 40 %", "Depleted", or empty when
    /// the robot reports no state for this consumable.
    pub remaining: String,
    /// How much is left, 0 to 100, when that can be told: percent
    /// consumables, and time ones with a known lifetime.
    pub percent: Option<u8>,
    /// Used up: the reset button turns orange.
    pub depleted: bool,
}

impl ConsumableRow {
    /// The question of the reset confirmation.
    pub fn reset_question(&self) -> String {
        format!("Do you really want to reset the {} consumable?", self.name)
    }
}

/// A number the way JavaScript prints it in a template string, as far as
/// consumable values go: no trailing ".0".
fn js_number(value: f64) -> String {
    value.to_string()
}

/// The row for a consumable the robot has, given its state if reported.
pub fn consumable_row(meta: &ConsumableMeta, state: Option<&ConsumableState>) -> ConsumableRow {
    let name = consumable_name(&meta.type_, Some(&meta.sub_type));
    let Some(state) = state else {
        return ConsumableRow {
            name,
            remaining: String::new(),
            percent: None,
            depleted: false,
        };
    };
    let value = state.remaining.value;
    let depleted = value <= 0.0;
    let remaining = if depleted {
        "Depleted".to_owned()
    } else if state.remaining.unit == "minutes" {
        format!(
            "Remaining: {}",
            seconds_to_humans((60.0 * value) as u64, false, true)
        )
    } else {
        format!("Remaining: {} %", js_number(value))
    };
    let fraction = if meta.unit == "percent" {
        Some(value / 100.0)
    } else {
        meta.max_value.map(|max| value / max)
    };
    let percent = fraction
        .filter(|f| !f.is_nan())
        .map(|f| (f * 100.0).round().clamp(0.0, 100.0) as u8);
    ConsumableRow {
        name,
        remaining,
        percent,
        depleted,
    }
}

/// The state belonging to a consumable: same type and sub type.
pub fn find_state<'a>(
    meta: &ConsumableMeta,
    states: &'a [ConsumableState],
) -> Option<&'a ConsumableState> {
    states
        .iter()
        .find(|s| s.type_ == meta.type_ && s.sub_type.as_deref() == Some(meta.sub_type.as_str()))
}

/// The help dialog's text (Markdown), as in `robot/res/ConsumablesHelp.ts`.
pub const CONSUMABLES_HELP: &str = r"
## Consumables

Consumables are components of the robot that need periodic cleaning, replacement or other maintenance work.

They come in two flavours, which are basically the same
- operating hours left
- percent left

At some point, they will become depleted, requiring you to do maintenance and reset them in the Valetudo UI.
This will restore them to either their manufacturer-dependent design operating hours or 100%.

Not maintaining your consumables may lead to performance degradation.<br/>
Still, Valetudo recommends manual inspection of the part in question. You _may_ be able to use it longer than the manufacturer recommends.


### Types of consumables

There are various types of consumables that require different treatment.

#### Brushes

Brushes come in different types such as main or side.
At some point, they are worn out and have to be replaced.

They often also require removal of tangled hair or similar for optimal performance, so you should keep an eye on them.

#### Filters

Vacuum-robots usually have some kind of filter, which needs periodic cleaning and replacing when it is worn out.

#### Sensors

Your robot has a few sensors such as cliff- or wall-distance-sensors, which are used for navigation and might get obstructed by dirt, debris, cobwebs or similar.
Cleaning them can usually be done with a soft cloth. Make sure to not scratch the sensors as they are vital to the robot's operation.

#### Wheels

Similarly to the sensors, it also makes sense to check the wheels from time to time and remove any dirt and debris.

#### Mops

While replacing mop pads might not always be necessary, it is strongly recommended to properly wash them from time to time.

";

/// The help dialog's text (Markdown), as in `robot/res/ConsumablesHelp.ts`.
pub const CONSUMABLES_HELP_PT: &str = r"
## Consumíveis

Consumíveis são componentes do robô que precisam de limpeza, substituição ou outro trabalho de manutenção periódica.

Eles vêm em duas variedades, que são basicamente a mesma coisa
- horas de operação restantes
- porcentagem restante

Em algum momento, eles ficarão esgotados, exigindo que você faça a manutenção e os reinicie na interface do Valetudo.
Isso os restaurará para as horas de operação de projeto definidas pelo fabricante ou para 100%.

Não manter seus consumíveis pode levar à degradação do desempenho.<br/>
Ainda assim, o Valetudo recomenda a inspeção manual da peça em questão. Você _pode_ conseguir usá-la por mais tempo do que o fabricante recomenda.


### Tipos de consumíveis

Existem vários tipos de consumíveis que exigem tratamento diferente.

#### Escovas

As escovas vêm em tipos diferentes, como a principal ou a lateral.
Em algum momento, elas se desgastam e precisam ser substituídas.

Muitas vezes elas também exigem a remoção de cabelos enrolados ou algo semelhante para um desempenho ideal, então você deve ficar de olho nelas.

#### Filtros

Os robôs aspiradores geralmente têm algum tipo de filtro, que precisa de limpeza periódica e substituição quando está desgastado.

#### Sensores

Seu robô tem alguns sensores, como os de distância de penhasco ou de parede, que são usados para a navegação e podem ficar obstruídos por sujeira, detritos, teias de aranha ou algo semelhante.
A limpeza deles geralmente pode ser feita com um pano macio. Tome cuidado para não arranhar os sensores, pois eles são vitais para o funcionamento do robô.

#### Rodas

Assim como os sensores, também faz sentido verificar as rodas de tempos em tempos e remover qualquer sujeira e detritos.

#### Esfregões

Embora substituir as almofadas do esfregão nem sempre seja necessário, é altamente recomendável lavá-las adequadamente de tempos em tempos.

";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::types::ConsumableRemaining;

    fn meta(type_: &str, sub_type: &str, unit: &str, max_value: Option<f64>) -> ConsumableMeta {
        ConsumableMeta {
            type_: type_.into(),
            sub_type: sub_type.into(),
            unit: unit.into(),
            max_value,
        }
    }

    fn state(type_: &str, sub_type: &str, value: f64, unit: &str) -> ConsumableState {
        ConsumableState {
            type_: type_.into(),
            sub_type: Some(sub_type.into()),
            remaining: ConsumableRemaining {
                value,
                unit: unit.into(),
            },
        }
    }

    #[test]
    fn time_consumables() {
        let brush = meta("brush", "main", "minutes", Some(18_000.0));
        let row = consumable_row(&brush, Some(&state("brush", "main", 9_000.0, "minutes")));
        assert_eq!(row.name, "Main Brush");
        assert_eq!(row.remaining, "Remaining: 6d 06h 00m");
        assert_eq!(row.percent, Some(50));
        assert!(!row.depleted);
        assert_eq!(
            row.reset_question(),
            "Do you really want to reset the Main Brush consumable?"
        );

        // Without a known lifetime there is no bar.
        let filter = meta("filter", "main", "minutes", None);
        let row = consumable_row(&filter, Some(&state("filter", "main", 330.0, "minutes")));
        assert_eq!(row.remaining, "Remaining: 0d 05h 30m");
        assert_eq!(row.percent, None);
    }

    #[test]
    fn percent_consumables() {
        let mop = meta("mop", "main", "percent", None);
        let row = consumable_row(&mop, Some(&state("mop", "main", 40.0, "percent")));
        assert_eq!(row.name, "Main Mop");
        assert_eq!(row.remaining, "Remaining: 40 %");
        assert_eq!(row.percent, Some(40));
        let row = consumable_row(&mop, Some(&state("mop", "main", 12.5, "percent")));
        assert_eq!(row.remaining, "Remaining: 12.5 %");
        assert_eq!(row.percent, Some(13));
        // More than full is drawn as full.
        let row = consumable_row(&mop, Some(&state("mop", "main", 130.0, "percent")));
        assert_eq!(row.percent, Some(100));
    }

    #[test]
    fn depleted_and_missing() {
        let brush = meta("brush", "side_right", "minutes", Some(12_000.0));
        let row = consumable_row(&brush, Some(&state("brush", "side_right", 0.0, "minutes")));
        assert_eq!(row.remaining, "Depleted");
        assert_eq!(row.percent, Some(0));
        assert!(row.depleted);
        let row = consumable_row(
            &brush,
            Some(&state("brush", "side_right", -30.0, "minutes")),
        );
        assert_eq!(
            (row.remaining.as_str(), row.percent, row.depleted),
            ("Depleted", Some(0), true)
        );

        let row = consumable_row(&brush, None);
        assert_eq!(row.name, "Right Brush");
        assert_eq!(
            (row.remaining.as_str(), row.percent, row.depleted),
            ("", None, false)
        );
    }

    #[test]
    fn states_are_matched_by_type_and_sub_type() {
        let states = [
            state("brush", "main", 1.0, "minutes"),
            state("brush", "side_right", 2.0, "minutes"),
            state("filter", "main", 3.0, "minutes"),
        ];
        let find =
            |t, s| find_state(&meta(t, s, "minutes", None), &states).map(|s| s.remaining.value);
        assert_eq!(find("brush", "side_right"), Some(2.0));
        assert_eq!(find("filter", "main"), Some(3.0));
        assert_eq!(find("filter", "secondary"), None);
        assert_eq!(find("mop", "main"), None);
    }

    #[test]
    fn help_text_is_markdown() {
        assert!(CONSUMABLES_HELP.trim_start().starts_with("## Consumables"));
        assert!(CONSUMABLES_HELP.contains("#### Mops"));
    }
}
