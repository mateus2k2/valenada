//! A tiny, non-reactive internationalization layer.
//!
//! The active language is read once at startup from the browser's
//! `localStorage` (key `valenada_lang`) and cached in a `OnceLock`. Every
//! user-visible string is wrapped in [`tr`], which returns the pt-BR
//! translation when the active language is [`Lang::PtBr`] and falls back to
//! the given English source string otherwise.
//!
//! Because the language is fixed for the lifetime of the page, there is no
//! reactive re-render: switching the language writes `localStorage` and
//! reloads the page (see the language switcher on the Valetudo options page),
//! after which every `tr` call reads the new language.

use std::sync::OnceLock;

/// The languages the UI can be shown in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    PtBr,
}

impl Lang {
    /// The `localStorage` string for this language.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::PtBr => "pt-br",
        }
    }

    fn from_code(code: &str) -> Option<Lang> {
        match code {
            "en" => Some(Lang::En),
            "pt-br" => Some(Lang::PtBr),
            _ => None,
        }
    }
}

/// `localStorage` key holding the active language code.
pub const LANG_KEY: &str = "valenada_lang";

static ACTIVE: OnceLock<Lang> = OnceLock::new();

/// Reads the active language from `localStorage` and caches it. Call once,
/// early in app startup. Defaults to [`Lang::En`] when unset or unknown.
#[cfg(target_arch = "wasm32")]
pub fn init() {
    let lang = crate::util::browser::local_storage_get(LANG_KEY)
        .as_deref()
        .and_then(Lang::from_code)
        .unwrap_or(Lang::En);
    let _ = ACTIVE.set(lang);
}

/// The active language (defaults to English until [`init`] runs).
pub fn active() -> Lang {
    *ACTIVE.get_or_init(|| Lang::En)
}

/// Translates a user-visible English source string into the active language.
/// Falls back to the English source when there is no translation.
pub fn tr(en: &str) -> String {
    match active() {
        Lang::En => en.to_string(),
        Lang::PtBr => pt_br(en).unwrap_or(en).to_string(),
    }
}

/// The pt-BR translation table: English source string => pt-BR translation.
/// Returns `None` when there is no translation (callers fall back to English).
fn pt_br(en: &str) -> Option<&'static str> {
    let translated = match en {
        // ---- Common actions / buttons ----
        "Save" => "Salvar",
        "Cancel" => "Cancelar",
        "Apply" => "Aplicar",
        "OK" => "OK",
        "Close" => "Fechar",
        "Delete" => "Excluir",
        "Add" => "Adicionar",
        "Edit" => "Editar",
        "Go" => "Ir",
        "Enable" => "Ativar",
        "Disable" => "Desativar",
        "Understood" => "Entendido",
        "Retry" => "Tentar novamente",
        "Refresh" => "Atualizar",
        "Reset" => "Redefinir",
        "Clear" => "Limpar",
        "Done" => "Concluído",
        "Back" => "Voltar",
        "Next" => "Próximo",
        "Confirm" => "Confirmar",
        "Yes" => "Sim",
        "No" => "Não",
        "Loading" => "Carregando",
        "Loading..." => "Carregando...",
        "Error" => "Erro",

        // ---- Top navigation / app bar ----
        "Home" => "Início",
        "Settings" => "Configurações",
        "Controls" => "Controles",
        "Robot" => "Robô",
        "Map" => "Mapa",
        "About" => "Sobre",
        "System Information" => "Informações do Sistema",
        "Log" => "Registro",

        // ---- Home page ----
        "Connecting ..." => "Conectando ...",
        "Starting ..." => "Iniciando ...",
        "Cleaning" => "Limpando",
        "Paused" => "Pausado",
        "Returning to dock" => "Retornando à base",
        "Docked" => "Na base",
        "Idle" => "Ocioso",
        "Error ..." => "Erro ...",
        "Manual control" => "Controle manual",
        "Moving" => "Movendo",
        "Start" => "Iniciar",
        "Stop" => "Parar",
        "Pause" => "Pausar",
        "Locate" => "Localizar",
        "Battery" => "Bateria",
        "Charging" => "Carregando",
        "Discharging" => "Descarregando",
        "Fan Speed" => "Velocidade de Sucção",
        "Water Grade" => "Nível de Água",
        "Operation Mode" => "Modo de Operação",

        // ---- Fan speed / presets ----
        "Off" => "Desligado",
        "Min" => "Mínimo",
        "Low" => "Baixo",
        "Medium" => "Médio",
        "High" => "Alto",
        "Max" => "Máximo",
        "Turbo" => "Turbo",

        // ---- Cleaning / segments / zones ----
        "Segments" => "Cômodos",
        "Segment" => "Cômodo",
        "Zones" => "Zonas",
        "Zone" => "Zona",
        "Go To" => "Ir Para",
        "Clean" => "Limpar",
        "Clean Segments" => "Limpar Cômodos",
        "Clean Zones" => "Limpar Zonas",
        "Start cleaning" => "Iniciar limpeza",
        "Cleanup" => "Limpeza",

        // ---- Settings menu list ----
        "Robot Settings" => "Configurações do Robô",
        "Connectivity" => "Conectividade",
        "Map Management" => "Gerenciamento de Mapa",
        "MQTT Connectivity" => "Conectividade MQTT",
        "Networking" => "Rede",
        "Timers" => "Agendamentos",
        "Consumables" => "Consumíveis",
        "Quirks" => "Peculiaridades",

        // ---- Valetudo options page ----
        "Valenada Options" => "Opções do Valenada",
        "Tunables and actions provided by Valenada" => {
            "Ajustes e ações fornecidos pelo Valenada"
        }
        "Restore Default Configuration" => "Restaurar Configuração Padrão",
        "This will only affect Valetudo" => "Isso afetará apenas o Valetudo",
        "Restore default Valetudo configuration?" => "Restaurar configuração padrão do Valetudo?",
        "Custom Friendly Name" => "Nome Amigável Personalizado",
        "Set a custom friendly name for Network Advertisement, MQTT etc." => {
            "Defina um nome amigável personalizado para Anúncio de Rede, MQTT etc."
        }
        "Update Channel" => "Canal de Atualização",
        "Select the channel used by the inbuilt updater" => {
            "Selecione o canal usado pelo atualizador integrado"
        }
        "Analytics" => "Análises",
        "Learn how we use your data" => "Saiba como usamos seus dados",
        "Language" => "Idioma",
        "Select the language used by the Valenada UI" => {
            "Selecione o idioma usado pela interface do Valenada"
        }
        "Camera Streaming" => "Transmissão da Câmera",
        "See what your robot sees" => "Veja o que o seu robô vê",
        "Setup incomplete" => "Configuração incompleta",
        "Disable camera streaming?" => "Desativar transmissão da câmera?",
        "You're not done yet!" => "Você ainda não terminou!",
        "Note" => "Nota",

        // ---- Settings / common ----
        "Firmware" => "Firmware",
        "Update" => "Atualização",
        "Updater" => "Atualizador",
        "Carpet" => "Tapete",
        "Dock" => "Base",
        "Charger" => "Base de Carregamento",
        "Obstacle" => "Obstáculo",
        "Virtual Wall" => "Parede Virtual",
        "Restricted Zone" => "Zona Restrita",

        // ---- Navigation / page titles (router MENU) ----
        "Statistics" => "Estatísticas",
        "Camera" => "Câmera",
        "Options" => "Opções",
        "Map Options" => "Opções do Mapa",
        "Segment Management" => "Gerenciamento de Cômodos",
        "Virtual Restriction Management" => "Gerenciamento de Restrições Virtuais",
        "Map Annotations" => "Anotações do Mapa",
        "Saved Maps" => "Mapas Salvos",
        "Robot Coverage Map" => "Mapa de Cobertura do Robô",
        "Spectator Map" => "Mapa de Espectador",
        "Connectivity Options" => "Opções de Conectividade",
        "Auth Settings" => "Configurações de Autenticação",
        "Network Advertisement" => "Anúncio de Rede",
        "NTP Connectivity" => "Conectividade NTP",
        "Wi-Fi Connectivity" => "Conectividade Wi-Fi",
        "Robot Options" => "Opções do Robô",
        "System Options" => "Opções do Sistema",
        "Audio Files" => "Arquivos de Áudio",
        "Debug Sensors" => "Sensores de Depuração",
        "Misc" => "Diversos",
        "AI Assistant" => "Assistente de IA",
        "General Help" => "Ajuda Geral",
        "About Valenada" => "Sobre o Valenada",

        // ---- App bar / drawer ----
        "Dark mode" => "Modo escuro",
        "Links" => "Links",
        "Donate" => "Doar",
        "Menu" => "Menu",

        // ---- NotPorted placeholder ----
        "This page has not been ported to the Rust frontend yet." => {
            "Esta página ainda não foi portada para a interface em Rust."
        }
        "Back to Home" => "Voltar ao Início",

        // ---- Home controls ----
        "Error loading basic controls" => "Erro ao carregar os controles básicos",
        "Are you sure you want to start a full cleanup?" => {
            "Tem certeza de que deseja iniciar uma limpeza completa?"
        }
        "You currently have a pending MapAction." => {
            "Você tem uma ação de mapa pendente no momento."
        }
        "Hint:" => "Dica:",
        "You might instead be looking for the button on the bottom right of the map." => {
            "Talvez você esteja procurando o botão no canto inferior direito do mapa."
        }
        "Error loading robot state" => "Erro ao carregar o estado do robô",
        "Error loading" => "Erro ao carregar",
        "Components" => "Componentes",
        "Not OK" => "Não OK",
        "Error loading dock controls" => "Erro ao carregar os controles da base",
        "Attachments" => "Acessórios",
        "Error loading attachment state" => "Erro ao carregar o estado dos acessórios",
        "No attachments found" => "Nenhum acessório encontrado",
        "Current Statistics" => "Estatísticas Atuais",
        "Error loading current statistics" => "Erro ao carregar as estatísticas atuais",
        "Mode" => "Modo",
        "Fan" => "Sucção",
        "Water" => "Água",
        "Toggle controls" => "Alternar controles",

        // ---- Status values (StatusValue, snake_case; shown uppercased) ----
        "docked" => "na base",
        "idle" => "ocioso",
        "returning" => "retornando",
        "cleaning" => "limpando",
        "paused" => "pausado",
        "manual_control" => "controle manual",
        "moving" => "movendo",
        "error" => "erro",
        // StatusFlag
        "zone" => "zona",
        "segment" => "cômodo",
        "spot" => "ponto",
        "target" => "destino",
        "resumable" => "retomável",
        "mapping" => "mapeando",
        // DockStatusValue extras
        "pause" => "pausado",
        "emptying" => "esvaziando",
        "drying" => "secando",

        // ---- Preset friendly names ----
        "Custom" => "Personalizado",
        "Vacuum & Mop" => "Aspirar e Esfregar",
        "Vacuum then Mop" => "Aspirar depois Esfregar",
        "Vacuum" => "Aspirar",
        "Mop" => "Esfregar",

        // ---- Basic control / dock button labels ----
        "Resume" => "Retomar",
        "Dry" => "Secar",

        // ---- Dock component rows ----
        "Freshwater" => "Água limpa",
        "Wastewater" => "Água suja",
        "Detergent" => "Detergente",
        "Dustbag" => "Saco de pó",
        "Full" => "Cheio",
        "Missing" => "Ausente",
        "Unknown" => "Desconhecido",

        // ---- Splash ----
        "Something went wrong." => "Algo deu errado.",

        // ---- Welcome dialog ----
        "Welcome to Valenada" => "Bem-vindo ao Valenada",
        "It looks like it might be the first time that you're using Valenada on this robot." => {
            "Parece que esta pode ser a primeira vez que você usa o Valenada neste robô."
        }
        "The first step is usually to let the robot create a new map of your home. " => {
            "O primeiro passo geralmente é deixar o robô criar um novo mapa da sua casa. "
        }
        "Depending on your firmware, the map will allow you to clean specific rooms, add virtual walls and more." => {
            "Dependendo do seu firmware, o mapa permitirá limpar cômodos específicos, adicionar paredes virtuais e muito mais."
        }
        "There are some variations in the map creation process based on the model of robot. " => {
            "Há algumas variações no processo de criação do mapa conforme o modelo do robô. "
        }
        "For example, some robots might require you to enable map persistence first, whereas others might offer a dedicated Mapping Pass." => {
            "Por exemplo, alguns robôs podem exigir que você ative a persistência do mapa primeiro, enquanto outros podem oferecer uma Passagem de Mapeamento dedicada."
        }
        "For the initial mapping, please ensure that:" => {
            "Para o mapeamento inicial, certifique-se de que:"
        }
        "the robot is docked" => "o robô está na base",
        "all relevant doors are open" => "todas as portas relevantes estão abertas",
        "there are no loose cables lying around" => "não há cabos soltos pelo chão",
        "all areas you don't want it to go are blocked off" => {
            "todas as áreas aonde você não quer que ele vá estão bloqueadas"
        }
        "With that done, here's what you'll need to let your robot create a new map:" => {
            "Feito isso, veja o que você precisa para deixar o robô criar um novo mapa:"
        }
        "Persistent maps" => "Mapas persistentes",
        "Store a persistent map" => "Armazenar um mapa persistente",
        "Mapping Pass" => "Passagem de Mapeamento",
        "Create a new map" => "Criar um novo mapa",
        "Start mapping pass?" => "Iniciar passagem de mapeamento?",
        "Do you really want to start a mapping pass?" => {
            "Você realmente deseja iniciar uma passagem de mapeamento?"
        }
        "Full Cleanup" => "Limpeza Completa",
        "Start full cleanup?" => "Iniciar limpeza completa?",
        "The robot needs to return to the dock on its own to save the newly created map. Do not interfere with the cleanup or else it won't be saved." => {
            "O robô precisa retornar à base por conta própria para salvar o mapa recém-criado. Não interfira na limpeza, ou ele não será salvo."
        }
        "While watching your robot zip around, you might want to " => {
            "Enquanto assiste seu robô zanzar por aí, você pode querer "
        }
        "consider donating" => "considerar doar",
        "If you'd rather decide later, the donation link can also be found hiding unobtrusively at the bottom of the sidebar menu." => {
            "Se preferir decidir depois, o link de doação também pode ser encontrado discretamente no final do menu lateral."
        }
        "Now, please enjoy your cloud-free robot :)" => {
            "Agora, aproveite seu robô livre da nuvem :)"
        }
        "Hide" => "Ocultar",
        "Do not show again" => "Não mostrar novamente",

        _ => return None,
    };
    Some(translated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_english() {
        // Default language is English, so tr is the identity.
        assert_eq!(tr("Save"), "Save");
        assert_eq!(tr("some untranslated string"), "some untranslated string");
    }

    #[test]
    fn pt_br_table_has_translations() {
        assert_eq!(pt_br("Save"), Some("Salvar"));
        assert_eq!(pt_br("nonexistent"), None);
    }
}
