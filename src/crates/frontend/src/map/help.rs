//! The help texts of the map pages (Markdown), taken from the original's
//! `map/res/*.ts` and `options/res/Map*Help.ts`.

pub const SEGMENT_EDIT: &str = r#"## Segment Management

A segment is a partition of the map as decided by the robots' firmware.
Segments enable you to just clean one or more predefined areas. Most firmwares also allow naming them.

You may know them as rooms, however they don't necessarily have to be actual rooms.
There could for example be a segment, which is just the area around your dining table.

On most firmwares, the robot uses the segment data to optimize its navigation and drive the most efficient path.


You can select a segment by clicking on it. Depending on your firmware, you can then split it into two or give it a name.
If you select another segment, you can also join the two to form one bigger segment if the firmware allows that.


Segment colors are determined on-the-fly by the map renderer and don't mean anything. They're simply different so that you
can distinguish them from each other. From time to time segments might also change color because one or more of its pixels changed.

### Common issues/Questions

#### I don't see any segments

You can only edit segments if there are any. If you only see a blue map then you have no segments.

Make sure that you've done a full cleanup task with the robot returning to its dock on its own without any interruption.
This is usually required for the robot to split the map into segments.

Also, some firmwares might need you to manually enable the saving of persistent maps before starting that full cleanup task.

#### I can't split a segment

Sometimes, the cutting line placement needs some wiggling to work.
It is not required to carefully place the cutting line exactly between the wall pixels. In fact, this often prevents
a successful split. Try dragging it over the whole width/height of the segment instead of just parts of it.

In some room layouts, you also might have to split a segment multiple times and then rejoin some of those parts to get 
the desired result.

#### Can I delete a segment?

No.

"#;

pub const VIRTUAL_RESTRICTION_EDIT: &str = r#"## Virtual Restriction Management

Virtual restrictions are things such as virtual walls, no go areas or no mop areas, that either stop your robot
from driving somewhere all the time or just conditionally (e.g. when there's a specific attachment such as the mop attached to it).

You can use virtual restrictions to protect your fragile furniture from your robot or your fragile robot from your furniture.

Not all firmwares support all of those. Also, usually, there's a firmware-determined limit on how many virtual
restrictions you can have.


Keep in mind that while these work great most of the time, robots may sometimes forget where they are and then start
driving around not knowing anything about any of the previously configured virtual restrictions.
Make sure that they're not the only thing preventing a disaster.


Note that you won't see any map updates while editing unless you press refresh.
Therefore, don't forget to click save before refreshing and/or leaving this page to commit your changes.

"#;

pub const MAP_ANNOTATIONS: &str = r#"## Map Annotations

Map annotations are the generic concept to house any kind of "there is something on the map the robot needs to be aware of, which might not be reliably auto-determined".
For example, depending on firmware support, that could be a passable threshold, a curtain, a ramp or similar.

These things existing in the map make the firmware behave differently in some way relating to the location they're at.
It might then take a specific path or trust its obstacle avoidance less or really anything like that.

Specifically:

#### Thresholds

Thresholds hint the firmware that the obstacle it is seeing is actually something it can cross if it just tries harder.
Without the annotation, it might not realize that it can.

#### Ramps

Ramps hint the firmware that there is a working dedicated path to take to reach a specific area.
Without the annotation, it might not realize that it exists.

#### Curtains

Curtains hint the firmware that the obstacle it is looking at actually isn't one and that it can just drive into it.
Without the annotation, it doesn't realize that that is the case.

"#;

pub const ROBOT_COVERAGE_MAP: &str = r#"## Robot Coverage Map

By rendering the path with a much thicker stroke, this live map view allows you to easily spot areas that weren't reached
by the robot.

"#;

pub const ROBOT_COVERAGE_MAP_PT: &str = r#"## Mapa de Cobertura do Robô

Ao renderizar o trajeto com um traço muito mais grosso, esta visualização de mapa ao vivo permite que você identifique facilmente áreas que não foram alcançadas
pelo robô.

"#;

pub const MAP_MANAGEMENT: &str = r#"## Map Management

This page allows you to do map-related tasks. What exactly can be done here depends on your model of robot as well
as its firmware.<br/>If you don't see something on this page, it is likely not supported by your robot.

Some robots may require you to manually enable persistent maps before you can do most map-related things.
Others may not even allow disabling of persistent maps because why would you.

There are also some legacy robots, which don't feature persistent maps at all.

Some robots may require a full cleanup task including them returning to the dock on their own for a new map to be saved.
Others may either optionally allow for fast mapping via a mapping pass or even require a mapping pass before they can be used.

### Terminology

Please note that all these concepts need firmware support by your robot.
Not everything might be available on every robot. 

#### Segments

A segment is a partition of the map as decided by the robots' firmware.
Segments enable you to just clean one or more predefined areas. Most firmwares also allow naming them.

You may know them as rooms, however they don't necessarily have to be actual rooms.
There could for example be a segment, which is just the area around your dining table.

On most firmwares, the robot uses the segment data to optimize its navigation and drive the most efficient path.

#### Zones

Zones are just rectangles that you can draw on the map to send the robot there.
Depending on the firmware of your robot, it might accept just one or multiple zones as an input.
"#;

pub const MAP_MANAGEMENT_PT: &str = r#"## Gerenciamento de Mapas

Esta página permite que você realize tarefas relacionadas ao mapa. O que exatamente pode ser feito aqui depende do seu modelo de robô, bem
como do seu firmware.<br/>Se você não vir algo nesta página, provavelmente não é suportado pelo seu robô.

Alguns robôs podem exigir que você ative manualmente os mapas persistentes antes de poder fazer a maioria das coisas relacionadas ao mapa.
Outros podem nem permitir desativar os mapas persistentes, porque por que você faria isso.

Também existem alguns robôs antigos, que não têm mapas persistentes de forma alguma.

Alguns robôs podem exigir uma tarefa de limpeza completa, incluindo o retorno à base por conta própria, para que um novo mapa seja salvo.
Outros podem, opcionalmente, permitir um mapeamento rápido por meio de uma passagem de mapeamento ou até exigir uma passagem de mapeamento antes de poderem ser usados.

### Terminologia

Observe que todos esses conceitos precisam de suporte do firmware do seu robô.
Nem tudo pode estar disponível em todos os robôs.

#### Cômodos

Um cômodo é uma partição do mapa definida pelo firmware do robô.
Os cômodos permitem que você limpe apenas uma ou mais áreas predefinidas. A maioria dos firmwares também permite nomeá-los.

Você pode conhecê-los como cômodos, porém eles não precisam necessariamente ser cômodos de verdade.
Poderia, por exemplo, haver um cômodo que é apenas a área ao redor da sua mesa de jantar.

Na maioria dos firmwares, o robô usa os dados dos cômodos para otimizar sua navegação e percorrer o caminho mais eficiente.

#### Zonas

Zonas são apenas retângulos que você pode desenhar no mapa para enviar o robô até lá.
Dependendo do firmware do seu robô, ele pode aceitar apenas uma ou várias zonas como entrada.
"#;

pub const MAP_UTILITIES: &str = r#"## Map Utilities

In this section, you will find useful things built on top of the map data provided by the robot.

"#;

pub const MAP_UTILITIES_PT: &str = r#"## Utilitários de Mapa

Nesta seção, você encontrará coisas úteis construídas sobre os dados do mapa fornecidos pelo robô.

"#;
