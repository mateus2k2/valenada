//! The texts of the Valetudo pages (the original's `valetudo/res/*.ts` and
//! `valetudo/timers/res/TimersHelp.ts`): Markdown, written by the Valetudo
//! project (Apache-2.0). They are rendered with [`crate::util::markdown`].

/// Shown above the original "about" text, in this port's own words.
pub const ABOUT_PORT_NOTE: &str = r#"
This interface is valetudo-rs, a port of the Valetudo web interface to Rust.
The text below is the "About" text of Valetudo itself.
"#;

pub const ABOUT_PORT_NOTE_PT: &str = r#"
Esta interface é o valetudo-rs, um port da interface web do Valetudo para Rust.
O texto abaixo é o texto "Sobre" do próprio Valetudo.
"#;

pub const ABOUT_TEXT: &str = r#"
Valetudo is made, managed, maintained and more by me,
<a href="https://hypfer.de" rel="noopener" target="_blank">Sören Beye</a>, with occasional contributions by
<a href="https://github.com/Hypfer/Valetudo/graphs/contributors" rel="noopener" target="_blank">these awesome people</a>.
It would not exist without the foundational work of <a href="https://dontvacuum.me/" rel="noopener" target="_blank">Dennis Giese</a>,
whose ideas, work and expertise created the environmental conditions for Valetudo to form.

Initially, the idea was to have a list of all open-source libraries and tools used in the making of Valetudo here,
however, it was quickly discovered that that would not be viable, as an exhaustive list including all transitive
dependencies contains thousands of projects.

We're all standing on the shoulders of giants. (<a href="https://xkcd.com/2347/" rel="noopener" target="_blank">XKCD 2347</a>)

### License

Valetudo is licensed under <a href="https://github.com/Hypfer/Valetudo/blob/master/LICENSE" rel="noopener" target="_blank">the Apache-2.0 license</a>,
but I will spare you the boring wall of text that you won't read anyways, as honestly, the license doesn't really matter that much.
All relevant open-source licenses basically boil down to "no warranty/no liability" and "don't act in bad faith" with various ways of trying to enforce the latter.

Unfortunately though, reality has shown us that actually doing so often isn't a feasible task.
People still either ignore the license agreement entirely or slyly try to find some way of working around it in a legally
acceptable but obviously incorrect way.

Thus, I might as well paste ten pages of lorem ipsum here.

Just be nice, please. Thank you :)
"#;

pub const ABOUT_TEXT_PT: &str = r#"
O Valetudo é feito, gerenciado, mantido e muito mais por mim,
<a href="https://hypfer.de" rel="noopener" target="_blank">Sören Beye</a>, com contribuições ocasionais destas
<a href="https://github.com/Hypfer/Valetudo/graphs/contributors" rel="noopener" target="_blank">pessoas incríveis</a>.
Ele não existiria sem o trabalho fundamental de <a href="https://dontvacuum.me/" rel="noopener" target="_blank">Dennis Giese</a>,
cujas ideias, trabalho e conhecimento criaram as condições para que o Valetudo surgisse.

Inicialmente, a ideia era ter aqui uma lista de todas as bibliotecas e ferramentas de código aberto usadas na criação do Valetudo,
porém, logo se descobriu que isso não seria viável, pois uma lista exaustiva incluindo todas as
dependências transitivas contém milhares de projetos.

Estamos todos nos ombros de gigantes. (<a href="https://xkcd.com/2347/" rel="noopener" target="_blank">XKCD 2347</a>)

### Licença

O Valetudo é licenciado sob <a href="https://github.com/Hypfer/Valetudo/blob/master/LICENSE" rel="noopener" target="_blank">a licença Apache-2.0</a>,
mas vou te poupar do maçante paredão de texto que você não vai ler mesmo, pois, sinceramente, a licença não importa tanto assim.
Todas as licenças de código aberto relevantes basicamente se resumem a "sem garantia/sem responsabilidade" e "não aja de má-fé", com várias formas de tentar fazer valer a segunda.

Infelizmente, porém, a realidade nos mostrou que fazer isso muitas vezes não é uma tarefa viável.
As pessoas ou ignoram completamente o acordo de licença ou tentam, de forma manhosa, encontrar algum jeito de contorná-lo de uma maneira
legalmente aceitável, mas obviamente incorreta.

Sendo assim, eu bem poderia colar dez páginas de lorem ipsum aqui.

Apenas seja gentil, por favor. Obrigado :)
"#;

/// The general help. The section about the AI Assistant differs from the
/// original: this port has its own small responder instead of the ELIZA
/// library the original bundles, and the original's quotation from
/// Wikipedia is left out.
pub const HELP_TEXT: &str = r#"

Please note that this is just the general help section for answers that didn't fit elsewhere.
Look out for question mark buttons for more context-specific help.

### What are those triangles on the map?

Those are segment labels.
If a segment is considered active by the robot - meaning that it is part of the robots current task - the triangle will
point down. Otherwise, it will point up.

If you zoom in on a segment label, it will display the segment ID and its size in m².


### How do I open the controls of the home page on mobile?

Just tap on the bar at the bottom of the screen.

### How do I get the coordinates/parameters of segments/zones/go-to locations to trigger them via MQTT/REST?

Simply configure/select the segments/zones/go-to locations like you'd normally do and then long-press the button that would start the action.
This will bring up a dialog providing you with everything you'll need.

### What's up with the AI Assistant?

The "AI Assistant" feature is a joke about the joke that is our industry. In Valetudo it features a JavaScript implementation of ELIZA;
this port answers with a small pattern-matching responder of its own, written in the same spirit.
Created in 1966 by Joseph Weizenbaum, ELIZA was one of the very first chatbots and is famous for being one of the earliest programs to fool people into thinking that it passed the Turing test.

You can read more about ELIZA here: <a href="https://en.wikipedia.org/wiki/ELIZA" rel="noopener" target="_blank">https://en.wikipedia.org/wiki/ELIZA</a>

"#;

pub const HELP_TEXT_PT: &str = r#"

Observe que esta é apenas a seção de ajuda geral, para respostas que não couberam em outro lugar.
Fique atento aos botões de ponto de interrogação para obter ajuda mais específica do contexto.

### O que são aqueles triângulos no mapa?

Esses são os rótulos dos cômodos.
Se um cômodo for considerado ativo pelo robô - ou seja, se faz parte da tarefa atual do robô - o triângulo
apontará para baixo. Caso contrário, apontará para cima.

Se você der zoom em um rótulo de cômodo, ele exibirá o ID do cômodo e seu tamanho em m².


### Como abro os controles da página inicial no celular?

Basta tocar na barra na parte inferior da tela.

### Como obtenho as coordenadas/parâmetros de cômodos/zonas/locais de ir-para para acioná-los via MQTT/REST?

Simplesmente configure/selecione os cômodos/zonas/locais de ir-para como você normalmente faria e então pressione e segure o botão que iniciaria a ação.
Isso abrirá um diálogo com tudo o que você vai precisar.

### O que é essa história do Assistente de IA?

O recurso "Assistente de IA" é uma piada sobre a piada que é a nossa indústria. No Valetudo ele traz uma implementação em JavaScript do ELIZA;
este port responde com um pequeno respondedor de correspondência de padrões próprio, escrito no mesmo espírito.
Criado em 1966 por Joseph Weizenbaum, o ELIZA foi um dos primeiríssimos chatbots e é famoso por ser um dos primeiros programas a enganar as pessoas, fazendo-as acreditar que havia passado no teste de Turing.

Você pode ler mais sobre o ELIZA aqui: <a href="https://en.wikipedia.org/wiki/ELIZA" rel="noopener" target="_blank">https://en.wikipedia.org/wiki/ELIZA</a>

"#;

pub const UPDATER_HELP: &str = r#"
## Updater

The Valetudo updater is a convenience feature aiming to make life with Valetudo a bit easier.

As it is built with privacy in mind, you will have to manually click a button to make it search for newer versions of Valetudo.
No daily update check means no daily pings to some external server.

By default, it's polling the GitHub API, meaning that I am not able to collect any data about you.

**Note: The updater will always try to update you to the next chronological release. If you're multiple releases behind,
you will have to update multiple times in a row.**

As the updater is just a convenience feature, there might be situations in which it doesn't work. In those situations,
you will have to do a manual update, which usually involves SSH access to the robot.

Sometimes, a configuration change might enable you to use the updater. In other instances, your model of robot might not
be able to use the updater at all as there's not enough storage built in. This is not a bug. That's just how it is.

It is also worth noting that the updater won't update the robots firmware. It only updates the Valetudo binary.

"#;

pub const UPDATER_HELP_PT: &str = r#"
## Atualizador

O atualizador do Valetudo é um recurso de conveniência que visa tornar a vida com o Valetudo um pouco mais fácil.

Como ele foi feito com a privacidade em mente, você terá que clicar manualmente em um botão para que ele procure por versões mais novas do Valetudo.
Nenhuma verificação diária de atualização significa nenhum ping diário para algum servidor externo.

Por padrão, ele consulta a API do GitHub, o que significa que eu não consigo coletar nenhum dado sobre você.

**Nota: O atualizador sempre tentará atualizar você para a próxima versão cronológica. Se você estiver várias versões atrás,
terá que atualizar várias vezes seguidas.**

Como o atualizador é apenas um recurso de conveniência, pode haver situações em que ele não funcione. Nessas situações,
você terá que fazer uma atualização manual, o que geralmente envolve acesso SSH ao robô.

Às vezes, uma mudança de configuração pode permitir que você use o atualizador. Em outros casos, o seu modelo de robô pode não
conseguir usar o atualizador de jeito nenhum, por não ter armazenamento interno suficiente. Isso não é um bug. É simplesmente como as coisas são.

Também vale notar que o atualizador não atualiza o firmware do robô. Ele apenas atualiza o binário do Valetudo.

"#;

pub const TIMERS_HELP: &str = r#"
## Timers

Timers allow you to execute a task at a specified time (UTC).<br/>
If the system time isn't plausible (e.g. like when it has never been synced), no timers will be executed.

Please note that timers are evaluated and stored as UTC. They are only displayed in your current browser timezone.<br/>
This means that they will not follow any DST rules and thus will have to be updated manually if so required.
"#;

pub const TIMERS_HELP_PT: &str = r#"
## Agendamentos

Os agendamentos permitem executar uma tarefa em um horário especificado (UTC).<br/>
Se a hora do sistema não for plausível (por exemplo, quando nunca foi sincronizada), nenhum agendamento será executado.

Observe que os agendamentos são avaliados e armazenados em UTC. Eles são exibidos apenas no fuso horário atual do seu navegador.<br/>
Isso significa que não seguirão regras de horário de verão e, portanto, terão de ser atualizados manualmente se necessário.
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::markdown::to_html;

    #[test]
    fn texts_render_with_their_links_and_headings() {
        let about = to_html(ABOUT_TEXT);
        assert_eq!(about.matches("<a href=\"https://").count(), 5);
        assert_eq!(about.matches("</a>").count(), 5);
        assert!(about.contains("<h3>License</h3>"));
        assert!(about.contains(">Sören Beye</a>"));
        // Nothing of the raw anchors is left over as text.
        assert!(!about.contains("&lt;"));

        let help = to_html(HELP_TEXT);
        assert_eq!(help.matches("<h3>").count(), 4);
        assert!(help.contains("href=\"https://en.wikipedia.org/wiki/ELIZA\""));
        assert!(!help.contains("&lt;"));

        let updater = to_html(UPDATER_HELP);
        assert!(updater.starts_with("<h2>Updater</h2>"));
        assert!(updater.contains("<strong>Note: The updater will always"));
        assert!(updater.contains("in a row.</strong>"));

        let timers = to_html(TIMERS_HELP);
        assert!(timers.starts_with("<h2>Timers</h2>"));
        assert_eq!(timers.matches("<br>").count(), 2);

        assert!(to_html(ABOUT_PORT_NOTE).starts_with("<p>This interface is valetudo-rs"));
    }
}
