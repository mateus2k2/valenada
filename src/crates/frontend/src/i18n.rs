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

/// Returns `pt` when the active language is pt-BR, otherwise `en`. Used for
/// large pre-translated blocks (e.g. the Markdown help essays) where keeping
/// the whole English text as a lookup key would be impractical; the caller
/// supplies both the English source and its pt-BR translation directly.
pub fn tr_or(en: &str, pt: &str) -> String {
    match active() {
        Lang::En => en.to_string(),
        Lang::PtBr => pt.to_string(),
    }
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
        "Default" => "Padrão",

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
        "Wi-Fi setup hotspot" => "Ponto de acesso de configuração Wi-Fi",
        "Switch to setup hotspot (AP mode)" => "Mudar para o ponto de acesso de configuração (modo AP)",
        "Setup hotspot starting" => "Iniciando o ponto de acesso de configuração",
        "Can't reach the robot on your network, or want a clean setup? Switch it to its own Wi-Fi setup hotspot and reconfigure from there — no reset buttons, no SSH, no app. The robot returns to its previous Wi-Fi by itself if you don't finish." => "Não consegue acessar o robô na sua rede, ou quer uma configuração limpa? Mude-o para o próprio ponto de acesso de configuração Wi-Fi e reconfigure por lá — sem botões de reset, sem SSH, sem aplicativo. O robô volta sozinho para o Wi-Fi anterior se você não concluir.",
        "The robot is switching to a Wi-Fi setup hotspot. In about 15 seconds, connect your phone or computer to the open Wi-Fi network " => "O robô está mudando para um ponto de acesso de configuração Wi-Fi. Em cerca de 15 segundos, conecte seu celular ou computador à rede Wi-Fi aberta ",
        ", then open " => ", depois abra ",
        " and set your home Wi-Fi there." => " e configure o Wi-Fi da sua casa por lá.",
        "If you don't finish, the robot returns to its previous Wi-Fi by itself after a few minutes." => "Se você não concluir, o robô volta sozinho para o Wi-Fi anterior após alguns minutos.",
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

        // ---- Full-coverage pass (auto-generated, pt-BR) ----
        " (same name = same prompt)." => " (mesmo nome = mesmo prompt).",
        "(e.g. by \"making things more approachable\", or just plain \"growth\") inevitably invites in the need to introduce measures that fill that widening gap." => "(por exemplo, \"tornando as coisas mais acessíveis\" ou simplesmente \"crescimento\") inevitavelmente traz a necessidade de introduzir medidas que preencham essa lacuna cada vez maior.",
        "- a gap that widens the further those two circles have drifted apart." => "- uma lacuna que aumenta quanto mais esses dois círculos se distanciam.",
        ". Preview one in place, download it, or replace it with your own " => ". Visualize um no local, baixe-o ou substitua-o pelo seu próprio",
        "A map change is pending. Do you want to accept the new map?" => "Há uma alteração de mapa pendente. Deseja aceitar o novo mapa?",
        "A proper Webserver (e.g. nginx, Apache) is engineered and hardened to be public-facing. " => "Um servidor web adequado (por exemplo, nginx, Apache) é projetado e reforçado para ficar exposto publicamente.",
        "About Valetudo" => "Sobre o Valetudo",
        "Achieved at" => "Conquistado em",
        "Achievement Overview" => "Visão Geral das Conquistas",
        "Achievements" => "Conquistas",
        "Active" => "Ativo",
        "Additionally, a setup like that provides you with central access logs and the ability to implement a central auth." => "Além disso, uma configuração assim fornece registros de acesso centralizados e a capacidade de implementar autenticação central.",
        "Additionally, anything using TLS (e.g. the inbuilt Updater) also requires the correct current time to work." => "Além disso, qualquer coisa que use TLS (por exemplo, o atualizador integrado) também precisa da hora atual correta para funcionar.",
        "After pressing OK the page will refresh. However, you will most likely need to change the URL since the robot will connect to a new Wifi." => "Após pressionar OK, a página será atualizada. No entanto, você provavelmente precisará alterar a URL, já que o robô se conectará a uma nova rede Wi-Fi.",
        "Another common issue are incorrectly configured ACLs. Because the MQTT v3 protocol does not provide feedback on ACL failures, Valenada cannot report these, meaning that things fail silently." => "Outro problema comum são ACLs configuradas incorretamente. Como o protocolo MQTT v3 não fornece retorno sobre falhas de ACL, o Valenada não consegue relatá-las, de modo que as coisas falham silenciosamente.",
        "Another interesting intuitive takeaway of this visualization is that pulling these circles apart " => "Outra conclusão intuitiva interessante dessa visualização é que afastar esses círculos",
        "Apply new Wi-Fi configuration?" => "Aplicar nova configuração de Wi-Fi?",
        "Are you sure you want to apply the new Wifi settings?" => "Tem certeza de que deseja aplicar as novas configurações de Wi-Fi?",
        "As a developer, analytics help you to fill in the gap between your own perception and your user's perception " => "Como desenvolvedor, as análises ajudam você a preencher a lacuna entre a sua percepção e a percepção do seu usuário",
        "As you can see, the gap there is zero." => "Como você pode ver, a lacuna ali é zero.",
        "Avoid" => "Evitar",
        "Back in the real world, however, analytics are rarely just implemented purely to fill that knowledge and perception gap. " => "De volta ao mundo real, porém, as análises raramente são implementadas apenas para preencher essa lacuna de conhecimento e percepção.",
        "Battery (BMS)" => "Bateria (BMS)",
        "Browse, download and replace the robot's voice prompts" => "Navegue, baixe e substitua os avisos de voz do robô",
        "Brushes & pump (duty)" => "Escovas e bomba (ciclo)",
        "Bumper" => "Para-choque",
        "Bytes Received" => "Bytes Recebidos",
        "Bytes Sent" => "Bytes Enviados",
        "CPU Usage" => "Uso de CPU",
        "Camera and talk-back" => "Câmera e retorno de voz",
        "Cannot go to point while the robot is busy" => "Não é possível ir ao ponto enquanto o robô está ocupado",
        "Cannot start segment cleaning while the robot is busy" => "Não é possível iniciar a limpeza de cômodos enquanto o robô está ocupado",
        "Cannot start zone cleaning while the robot is busy" => "Não é possível iniciar a limpeza de zonas enquanto o robô está ocupado",
        "Change Wi-Fi configuration" => "Alterar configuração de Wi-Fi",
        "Check connection details and modify the configuration" => "Verifique os detalhes da conexão e modifique a configuração",
        "Check the documentation supplied with your robot for instructions on how to do so." => "Consulte a documentação fornecida com o seu robô para ver instruções de como fazer isso.",
        "Check the robots coverage" => "Verifique a cobertura do robô",
        "Cliff" => "Precipício",
        "Cliff / avoid / IR" => "Precipício / evitar / IR",
        "Configure firmware-specific quirks" => "Configure peculiaridades específicas do firmware",
        "Configure how Valenada and your robot communicate with the outside world" => "Configure como o Valenada e o seu robô se comunicam com o mundo externo",
        "Configure the duration of the auto-empty cycle." => "Configure a duração do ciclo de autoesvaziamento.",
        "Configure the integrated Network Time Protocol (NTP) client" => "Configure o cliente integrado de Protocolo de Tempo de Rede (NTP)",
        "Connect Valenada to your MQTT Broker" => "Conecte o Valenada ao seu Broker MQTT",
        "Connect with other applications" => "Conecte-se com outros aplicativos",
        "Connection Statistics" => "Estatísticas de Conexão",
        "Connects" => "Conexões",
        "Consumable without type/subType depleted" => "Consumível sem tipo/subtipo esgotado",
        "Control Bonjour/mDNS and SSDP/UPnP discoverability" => "Controle a descoberta via Bonjour/mDNS e SSDP/UPnP",
        "Cool people" => "Pessoas legais",
        "Create, modify and delete various other map stuff" => "Crie, modifique e exclua diversos outros elementos do mapa",
        "Create, modify and delete various virtual restrictions" => "Crie, modifique e exclua diversas restrições virtuais",
        "Current" => "Atual",
        "Current Level" => "Nível Atual",
        "Current language: " => "Idioma atual:",
        "Current robot time: " => "Hora atual do robô:",
        "Cutting Line" => "Linha de Corte",
        "Delete the current map" => "Excluir o mapa atual",
        "Dependency" => "Dependência",
        "Developers" => "Desenvolvedores",
        "Disable persistent maps?" => "Desativar mapas persistentes?",
        "Disconnects" => "Desconexões",
        "Do neat things with the map" => "Faça coisas interessantes com o mapa",
        "Do not disturb" => "Não perturbe",
        "Do you really want to disable persistent maps?" => "Você realmente deseja desativar os mapas persistentes?",
        "Do you really want to reset the map?" => "Você realmente deseja redefinir o mapa?",
        "Don't be confused by buttons labelled \"Reset\" close to a Wi-Fi LED." => "Não se confunda com botões rotulados \"Reset\" próximos a um LED de Wi-Fi.",
        "Download" => "Baixar",
        "Download a ValetudoMap data export to use with other tools" => "Baixe uma exportação de dados ValetudoMap para usar com outras ferramentas",
        "Downloading..." => "Baixando...",
        "Enable manual control" => "Ativar controle manual",
        "Enabled" => "Ativado",
        "Environment" => "Ambiente",
        "Error installing voice pack. Check the log for details." => "Erro ao instalar o pacote de voz. Verifique o registro para detalhes.",
        "Error loading DND configuration." => "Erro ao carregar a configuração de Não Perturbe.",
        "Error loading HTTP Basic Auth configuration" => "Erro ao carregar a configuração de Autenticação HTTP Básica",
        "Error loading MQTT configuration" => "Erro ao carregar a configuração do MQTT",
        "Error loading MQTT status" => "Erro ao carregar o status do MQTT",
        "Error loading NTP Client configuration" => "Erro ao carregar a configuração do Cliente NTP",
        "Error loading Network Advertisement configuration" => "Erro ao carregar a configuração de Anúncio de Rede",
        "Error loading Updater state" => "Erro ao carregar o estado do Atualizador",
        "Error loading Wi-Fi Status" => "Erro ao carregar o status do Wi-Fi",
        "Error loading audio files" => "Erro ao carregar os arquivos de áudio",
        "Error loading events" => "Erro ao carregar os eventos",
        "Error loading log" => "Erro ao carregar o registro",
        "Error loading manual controls" => "Erro ao carregar os controles manuais",
        "Error loading map data" => "Erro ao carregar os dados do mapa",
        "Error loading quirks." => "Erro ao carregar as peculiaridades.",
        "Error loading speaker state." => "Erro ao carregar o estado do alto-falante.",
        "Error loading statistics" => "Erro ao carregar as estatísticas",
        "Error loading voice pack management state." => "Erro ao carregar o estado do gerenciamento de pacotes de voz.",
        "Error: " => "Erro:",
        "Errors" => "Erros",
        "Events" => "Eventos",
        "Events and Notifications" => "Eventos e Notificações",
        "Export ValetudoMap" => "Exportar ValetudoMap",
        "Files" => "Arquivos",
        "Filter\u{2026}" => "Filtrar\u{2026}",
        "Fit map to view" => "Ajustar mapa à visualização",
        "For most Xiaomi-ecosystem-style robots, this means pressing and holding the two outer buttons (usually \"Home\" and \"Spot Clean\" or \"Home\" and \"Power\" if there are just two) until the robot talks to you." => "Para a maioria dos robôs do ecossistema Xiaomi, isso significa pressionar e segurar os dois botões externos (geralmente \"Home\" e \"Spot Clean\" ou \"Home\" e \"Power\", se houver apenas dois) até o robô falar com você.",
        "Free" => "Livre",
        "Front" => "Frente",
        "Go To Location" => "Ir Para Local",
        "HTTP Basic Auth" => "Autenticação HTTP Básica",
        "HTTP Basic Auth enabled" => "Autenticação HTTP Básica ativada",
        "Hash" => "Hash",
        "Help" => "Ajuda",
        "Here's the desired state of that visualization for Valenada:" => "Aqui está o estado desejado dessa visualização para o Valenada:",
        "I found an easter egg and all I got was this lousy notification." => "Encontrei um easter egg e tudo o que ganhei foi esta notificação sem graça.",
        "IR0 / IR1" => "IR0 / IR1",
        "If it is anything more special than that, you will find guidance for your model of robot on the \"Supported Robots\" page in the docs on " => "Se for algo mais específico que isso, você encontrará orientações para o seu modelo de robô na página \"Supported Robots\" da documentação em",
        "If you don't want to use a VPN, usage of a reverse proxy in front of Valenada and all of your other IoT and network services (e.g. Home Assistant, Jellyfin) is strongly recommended. " => "Se você não quiser usar uma VPN, o uso de um proxy reverso na frente do Valenada e de todos os seus outros serviços de IoT e rede (por exemplo, Home Assistant, Jellyfin) é fortemente recomendado.",
        "If you want to allow external access to your Valenada instance, consider using a VPN such as WireGuard or OpenVPN to ensure the safety of your network." => "Se você quiser permitir o acesso externo à sua instância do Valenada, considere usar uma VPN como WireGuard ou OpenVPN para garantir a segurança da sua rede.",
        "If you've entered your Wi-Fi credentials correctly, the robot should now join your network." => "Se você inseriu suas credenciais de Wi-Fi corretamente, o robô agora deve entrar na sua rede.",
        "Ignore certificate errors" => "Ignorar erros de certificado",
        "In an ideal world, any broker would work, but in reality, some only implement subsets of the MQTT spec. " => "Em um mundo ideal, qualquer broker funcionaria, mas, na realidade, alguns implementam apenas subconjuntos da especificação MQTT.",
        "In the future" => "No futuro",
        "Initializing..." => "Inicializando...",
        "Input mode" => "Modo de entrada",
        "Installing..." => "Instalando...",
        "Instead, they also often exist to cater to less factual and more emotionally resonant (or financially motivated) desires." => "Em vez disso, elas também existem frequentemente para atender a desejos menos factuais e mais emocionalmente ressonantes (ou motivados financeiramente).",
        "Interval (hours)" => "Intervalo (horas)",
        "It is also a networking feature obscure enough to still sometimes be broken by bad Wi-Fi driver or OS updates, misconfiguration or just broken hardware in general." => "É também um recurso de rede obscuro o suficiente para ainda, às vezes, ser quebrado por drivers de Wi-Fi ou atualizações de SO ruins, configuração incorreta ou simplesmente hardware defeituoso em geral.",
        "It is not recommended to disable this feature, as it will break those companion apps." => "Não é recomendável desativar esse recurso, pois ele quebrará esses aplicativos complementares.",
        "Iteration Count" => "Contagem de Iterações",
        "Just now" => "Agora mesmo",
        "Key" => "Chave",
        "L duty / curr" => "L duty / curr",
        "Language code" => "Código do idioma",
        "Last" => "Último",
        "Live motor and sensor telemetry" => "Telemetria ao vivo de motores e sensores",
        "Locate Robot" => "Localizar Robô",
        "MQTT enabled" => "MQTT ativado",
        "Make sure that you've thoroughly read the changelog to be aware of possible breaking changes." => "Certifique-se de ter lido atentamente o changelog para estar ciente de possíveis mudanças incompatíveis.",
        "Map Annotation Management" => "Gerenciamento de Anotações do Mapa",
        "Map Mode Selector" => "Seletor de Modo do Mapa",
        "Map Reset" => "Redefinição do Mapa",
        "Map Utilities" => "Utilitários do Mapa",
        "Map name" => "Nome do mapa",
        "Material" => "Material",
        "Message Statistics" => "Estatísticas de Mensagens",
        "Messages Received" => "Mensagens Recebidas",
        "Messages Sent" => "Mensagens Enviadas",
        "Modify the maps segments" => "Modifique os cômodos do mapa",
        "Monitor and reset consumable states" => "Monitore e redefina os estados dos consumíveis",
        "Mop L / R" => "Mop L / R",
        "NTP enabled" => "NTP ativado",
        "Network Advertisement enabled" => "Anúncio de Rede ativado",
        "New Wifi configuration is applying" => "A nova configuração de Wi-Fi está sendo aplicada",
        "No Wi-Fi networks found or background network scan still active" => "Nenhuma rede Wi-Fi encontrada ou a varredura de rede em segundo plano ainda está ativa",
        "No audio files found" => "Nenhum arquivo de áudio encontrado",
        "No events" => "Nenhum evento",
        "No quirks. You might want to reload" => "Nenhuma peculiaridade. Talvez você queira recarregar",
        "No robot information" => "Nenhuma informação do robô",
        "No runtime information" => "Nenhuma informação de runtime",
        "No saved maps" => "Nenhum mapa salvo",
        "No system host information" => "Nenhuma informação do host do sistema",
        "Not a number" => "Não é um número",
        "Not connected" => "Não conectado",
        "Note:" => "Nota:",
        "Obstacle Information" => "Informações do Obstáculo",
        "Offset: " => "Deslocamento:",
        "One common pitfall of these \"it just works\" technologies is that they're incredibly hard to debug the moment they don't anymore. " => "Uma armadilha comum dessas tecnologias que \"simplesmente funcionam\" é que elas são incrivelmente difíceis de depurar no momento em que deixam de funcionar.",
        "PSK/Password" => "PSK/Senha",
        "Password" => "Senha",
        "Please join the robot to your Wi-Fi network to start using Valenada" => "Conecte o robô à sua rede Wi-Fi para começar a usar o Valenada",
        "Please keep in mind that each update can require troubleshooting post-update." => "Lembre-se de que cada atualização pode exigir solução de problemas após a atualização.",
        "Please note that the coordinates displayed here can become invalid if the underlying map changes." => "Observe que as coordenadas exibidas aqui podem se tornar inválidas se o mapa subjacente mudar.",
        "Port" => "Porta",
        "Press to scan for Wi-Fi networks" => "Pressione para procurar redes Wi-Fi",
        "Proximity does not mean that they're related. Instead, they usually factory-reset the machine, which is not what you want." => "Proximidade não significa que estejam relacionados. Em vez disso, eles geralmente restauram a máquina de fábrica, o que não é o que você quer.",
        "Pump" => "Bomba",
        "R duty / curr" => "R duty / curr",
        "Reconnects" => "Reconexões",
        "Rename" => "Renomear",
        "Rename Segment" => "Renomear Cômodo",
        "Rename map" => "Renomear mapa",
        "Renamed map" => "Mapa renomeado",
        "Replace" => "Substituir",
        "Reset consumable?" => "Redefinir consumível?",
        "Reset map?" => "Redefinir mapa?",
        "Restrict access to Valenada" => "Restringir o acesso ao Valenada",
        "Robot state" => "Estado do robô",
        "Robot-managed Map Features" => "Recursos do Mapa Gerenciados pelo Robô",
        "Roll / Side" => "Roll / Side",
        "Runtime Information" => "Informações de Runtime",
        "SSID/Wi-Fi name" => "SSID/Nome do Wi-Fi",
        "Save configuration" => "Salvar configuração",
        "Saved successfully" => "Salvo com sucesso",
        "Scanning..." => "Procurando...",
        "See more results" => "Ver mais resultados",
        "Segment Material" => "Material do Cômodo",
        "Segment name" => "Nome do cômodo",
        "Select if and/or how much the dock should heat the water used to rinse the mop pads." => "Selecione se e/ou quanto a base deve aquecer a água usada para enxaguar as mopas.",
        "Select if and/or how often the dock should auto-empty the robot." => "Selecione se e/ou com que frequência a base deve esvaziar o robô automaticamente.",
        "Select what action the robot should take if it detects carpet while mopping." => "Selecione a ação que o robô deve tomar se detectar tapete durante o esfregão.",
        "Send" => "Enviar",
        "Server" => "Servidor",
        "Session ended. Start a new one?" => "Sessão encerrada. Iniciar uma nova?",
        "Side" => "Lateral",
        "So for that, here's the final visualization to complete the trifecta:" => "Então, para isso, aqui está a visualização final para completar a trinca:",
        "SoC / Temp" => "SoC / Temp",
        "Software analytics allow teams to build better software and focus their resources on what matters, " => "As análises de software permitem que as equipes criem softwares melhores e concentrem seus recursos no que importa,",
        "Some supported robots may have dedicated connectivity buttons you need to press and hold. " => "Alguns robôs compatíveis podem ter botões de conectividade dedicados que você precisa pressionar e segurar.",
        "Speaker" => "Alto-falante",
        "Start over" => "Recomeçar",
        "State" => "Estado",
        "Successfully downloaded " => "Baixado com sucesso",
        "Switch" => "Trocar",
        "Switch between and rename stored maps" => "Alterne entre mapas armazenados e renomeie-os",
        "Switch between the maps the robot has stored (e.g. one per floor), and rename them" => "Alterne entre os mapas que o robô armazenou (por exemplo, um por andar) e renomeie-os",
        "Switch to this map" => "Mudar para este mapa",
        "Switched map" => "Mapa trocado",
        "System Host Information" => "Informações do Host do Sistema",
        "System Memory (RAM)" => "Memória do Sistema (RAM)",
        "Tell me about your problems..." => "Conte-me sobre os seus problemas...",
        "The MQTT Topic structure will look like this:" => "A estrutura de Tópicos MQTT será assim:",
        "The Updater is currently busy" => "O Atualizador está ocupado no momento",
        "The Updater is currently downloading version" => "O Atualizador está baixando a versão no momento",
        "The Updater is in a state this interface does not know." => "O Atualizador está em um estado que esta interface não conhece.",
        "The Updater was disabled in the Valetudo config." => "O Atualizador foi desativado na configuração do Valetudo.",
        "The beauty of that approach is that the \"analytics\" are collected by developers simply feeling the pain themselves, " => "A beleza dessa abordagem é que as \"análises\" são coletadas pelos próprios desenvolvedores sentindo a dor na pele,",
        "The clips the robot speaks, served from " => "Os áudios que o robô fala, servidos de",
        "The dust bin is full. Please empty it." => "O reservatório de pó está cheio. Por favor, esvazie-o.",
        "The hackers call this (among other things) \"scratching your own itch\" - or \"spa\u{df} am ger\u{e4}t\" for short." => "Os hackers chamam isso (entre outras coisas) de \"scratching your own itch\" - ou \"spa\u{df} am ger\u{e4}t\", abreviando.",
        "The industry calls this (among other things) \"eating your own dog food\" - or \"dogfooding\" for short." => "A indústria chama isso (entre outras coisas) de \"eating your own dog food\" - ou \"dogfooding\", abreviando.",
        "The mop is still attached to the robot." => "O esfregão ainda está acoplado ao robô.",
        "The robot may also have come with a manual by the vendor, which might contain guidance." => "O robô também pode ter vindo com um manual do fabricante, que pode conter orientações.",
        "The robot will play a sound to announce its location" => "O robô tocará um som para anunciar sua localização",
        "There may be newer versions of Valetudo available." => "Pode haver versões mais recentes do Valetudo disponíveis.",
        "These features are managed and provided by the robot's firmware" => "Esses recursos são gerenciados e fornecidos pelo firmware do robô",
        "They are, however, optional, as you just need to know the IP of the robot to talk with Valenada. " => "Eles são, no entanto, opcionais, pois você só precisa saber o IP do robô para se comunicar com o Valenada.",
        "They're using Multicast broadcasts, which, by-default, cannot traverse subnet boundaries. " => "Eles usam transmissões Multicast que, por padrão, não conseguem atravessar os limites de sub-rede.",
        "Thinking..." => "Pensando...",
        "This robot does not support manual control." => "Este robô não suporta controle manual.",
        "This robot does not support total statistics." => "Este robô não suporta estatísticas totais.",
        "This robot has no stored maps yet" => "Este robô ainda não tem mapas armazenados",
        "This will delete the currently stored map." => "Isso excluirá o mapa atualmente armazenado.",
        "Thus, if you're experiencing any issues, try Mosquitto." => "Portanto, se você estiver tendo problemas, experimente o Mosquitto.",
        "Time sync disabled" => "Sincronização de hora desativada",
        "Time sync enabled" => "Sincronização de hora ativada",
        "Time sync successful" => "Sincronização de hora bem-sucedida",
        "Timeout (seconds)" => "Tempo limite (segundos)",
        "To allow quick autodiscovery by the companion apps, Valenada advertises its presence on your local network using mDNS/Bonjour and SSDP/UPnP. " => "Para permitir a descoberta automática rápida pelos aplicativos complementares, o Valenada anuncia sua presença na sua rede local usando mDNS/Bonjour e SSDP/UPnP.",
        "To connect your robot to a different Wi-Fi network, you need to do a Wi-Fi reset and then configure the new one using Valenada. " => "Para conectar o robô a uma rede Wi-Fi diferente, você precisa fazer um reset de Wi-Fi e então configurar a nova usando o Valenada.",
        "Toggle password visibility" => "Alternar visibilidade da senha",
        "Toggle visibility" => "Alternar visibilidade",
        "Total" => "Total",
        "Trend" => "Tendência",
        "Tunables and actions provided by the robot's firmware" => "Ajustes e ações fornecidos pelo firmware do robô",
        "URL" => "URL",
        "Unknown SSID" => "SSID desconhecido",
        "Username" => "Usuário",
        "Users" => "Usuários",
        "Valenada is developed against and tested with the Mosquitto MQTT broker." => "O Valenada é desenvolvido e testado com o broker MQTT Mosquitto.",
        "Valenada needs a synchronized clock for timers to work and the log timestamps to make sense. " => "O Valenada precisa de um relógio sincronizado para que os agendamentos funcionem e os horários do registro façam sentido.",
        "Valenada will by default try to block access from public-routable IP addresses for your safety and convenience." => "Por padrão, o Valenada tentará bloquear o acesso de endereços IP roteáveis publicamente, para sua segurança e conveniência.",
        "Value" => "Valor",
        "Version" => "Versão",
        "Voice packs" => "Pacotes de voz",
        "Voice prompts" => "Avisos de voz",
        "Voltage" => "Tensão",
        "Volume" => "Volume",
        "Watch it clean" => "Assista à limpeza",
        "Wheels" => "Rodas",
        "Wi-Fi configuration is applying" => "A configuração de Wi-Fi está sendo aplicada",
        "You are already running the latest version of Valetudo (" => "Você já está executando a versão mais recente do Valetudo (",
        "You are currently running Valetudo " => "Você está executando atualmente o Valetudo",
        "You can always revert back to the integrated Wifi Hotspot. " => "Você sempre pode reverter para o Hotspot Wi-Fi integrado.",
        "You can get that from your router's webinterface and then e.g., create a browser bookmark for it." => "Você pode obter isso na interface web do seu roteador e, por exemplo, criar um favorito no navegador para ele.",
        "You can now close this page." => "Agora você pode fechar esta página.",
        "Zeroconf Hostname" => "Nome de host Zeroconf",
        "\u{1F3A4} Talk" => "\u{1F3A4} Falar",
        "\u{23F9} Stop & send" => "\u{23F9} Parar e enviar",
        "camera" => "câmera",
        "line that goes up" => "linha que sobe",
        "when the Venn diagram of the team and the target demographic looks somewhat like this:" => "quando o diagrama de Venn da equipe e do público-alvo se parece mais ou menos com isto:",
        "which neatly bypasses the need to maintain cloud infrastructure to ingest usage metrics." => "o que elegantemente elimina a necessidade de manter infraestrutura em nuvem para ingerir métricas de uso.",

        // ---- Full-coverage pass (auto-generated, pt-BR) ----
        "Forward" => "Avançar",
        "Backward" => "Recuar",
        "Rotate clockwise" => "Girar no sentido horário",
        "Rotate counterclockwise" => "Girar no sentido anti-horário",
        "The camera is streaming, but this frontend cannot decode the video yet." => "A câmera está transmitindo, mas esta interface ainda não consegue decodificar o vídeo.",
        "Keyboard" => "Teclado",
        "Clean segments" => "Limpar cômodos",
        "Clean zones" => "Limpar zonas",
        "To start a cleanup of the currently selected segments with the currently configured parameters via MQTT or REST, simply use this payload." => "Para iniciar uma limpeza dos cômodos selecionados com os parâmetros configurados via MQTT ou REST, basta usar este payload.",
        "To start a cleanup of the currently drawn zones with the currently configured parameters via MQTT or REST, simply use this payload." => "Para iniciar uma limpeza das zonas desenhadas com os parâmetros configurados via MQTT ou REST, basta usar este payload.",
        " to the currently selected location via MQTT or REST, simply use this payload." => " para o local selecionado via MQTT ou REST, basta usar este payload.",
        "Editing segments requires the robot to be docked" => "Editar cômodos requer que o robô esteja na base",
        "Editing map annotations requires the robot to be docked" => "Editar anotações do mapa requer que o robô esteja na base",
        "Editing virtual restrictions requires the robot to be docked" => "Editar restrições virtuais requer que o robô esteja na base",
        "Please select a segment to start editing" => "Selecione um cômodo para começar a editar",
        "Generic" => "Genérico",
        "Tile" => "Azulejo",
        "Wood" => "Madeira",
        "Carpet (High)" => "Tapete (Alto)",
        "Carpet (Low)" => "Tapete (Baixo)",
        "Wood (Horizontal)" => "Madeira (Horizontal)",
        "Wood (Vertical)" => "Madeira (Vertical)",
        "Check for Updates" => "Verificar Atualizações",
        "Download Update" => "Baixar Atualização",
        "Apply Update" => "Aplicar Atualização",
        "Download Update?" => "Baixar atualização?",
        "Apply Update?" => "Aplicar atualização?",
        "Do you want to apply the downloaded update? The robot may reboot during this procedure." => "Deseja aplicar a atualização baixada? O robô pode reiniciar durante este procedimento.",
        "Do you want to download the displayed Valetudo update?" => "Deseja baixar a atualização do Valetudo exibida?",
        "Please make sure to fully read the provided changelog as it may contain breaking changes as well as other relevant information." => "Certifique-se de ler totalmente o changelog fornecido, pois ele pode conter mudanças incompatíveis e outras informações relevantes.",
        "Not yet achieved" => "Ainda não conquistado",

        // ---- Full-coverage pass (auto-generated, pt-BR) ----
        "Manufacturer" => "Fabricante",
        "Model" => "Modelo",
        "Valetudo Implementation" => "Implementação do Valetudo",
        "Firmware Version" => "Versão do Firmware",
        "Release" => "Versão",
        "Embedded" => "Embarcado",
        "System ID" => "ID do Sistema",
        "Hostname" => "Nome do host",
        "Arch" => "Arquitetura",
        "Uptime" => "Tempo de atividade",
        "System" => "Sistema",
        "Valetudo uptime" => "Tempo de atividade do Valetudo",
        "Reincarnation" => "Reencarnação",
        "Possible" => "Possível",
        "Impossible" => "Impossível",
        "Generation" => "Geração",

        // ---- Timers pass (auto-generated, pt-BR) ----
        " right now?" => " agora?",
        "Action" => "Ação",
        "Add new timer" => "Adicionar novo agendamento",
        "Add timer" => "Adicionar agendamento",
        "Available segments" => "Cômodos disponíveis",
        "Custom Label" => "Rótulo personalizado",
        "Delete timer?" => "Excluir agendamento?",
        "Do you really want to delete " => "Você realmente deseja excluir ",
        "Do you really want to execute " => "Você realmente deseja executar ",
        "Drag to reorder" => "Arraste para reordenar",
        "Edit timer" => "Editar agendamento",
        "Error loading timers" => "Erro ao carregar os agendamentos",
        "Execute now" => "Executar agora",
        "Execute timer?" => "Executar agendamento?",
        "Iteration" => "Repetição",
        "Iterations" => "Repetições",
        "Preset" => "Predefinição",
        "Remove" => "Remover",
        "Select time (" => "Selecionar horário (",
        "Selected segments" => "Cômodos selecionados",
        "Timer" => "Agendamento",
        "Unnamed segment" => "Cômodo sem nome",
        "Use custom order" => "Usar ordem personalizada",
        "You currently don't have any timers configured in Valetudo." => "Você ainda não tem nenhum agendamento configurado no Valetudo.",
        "this timer" => "este agendamento",
        "General" => "Geral",
        "Schedule" => "Agenda",
        "Pre-Actions" => "Pré-Ações",
        "Fan speed" => "Velocidade de sucção",
        "Clean type" => "Tipo de limpeza",
        "Passes" => "Passagens",
        "Full cleanup" => "Limpeza completa",
        "Segment cleanup" => "Limpeza de cômodos",
        "Set Fan to" => "Definir sucção para",
        "Set Water to" => "Definir água para",
        "Set Mode to" => "Definir modo para",
        "Monday" => "Segunda-feira",
        "Tuesday" => "Terça-feira",
        "Wednesday" => "Quarta-feira",
        "Thursday" => "Quinta-feira",
        "Friday" => "Sexta-feira",
        "Saturday" => "Sábado",
        "Sunday" => "Domingo",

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
