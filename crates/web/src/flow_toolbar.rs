//! Barra del editor de flujos: una sola fila con lo de todos los días; el resto, en «⋯».
use crate::flows::{ed, Ed, Pane, H};
use crate::state::{app, ConfirmAction, Modal};
use leptos::prelude::*;
use leptos::task::spawn_local;

#[component]
pub fn Toolbar() -> impl IntoView {
    let (a, ed) = (app(), ed());
    view! {
        <div class="ftool">
            <div class="tgroup" title="Flujo abierto: cámbialo desde la barra lateral">
                <input class="in ftitle" data-noac title="Nombre del flujo" prop:value=move || ed.flow.with(|f| f.name.clone())
                    on:change=move |e| { let v = event_target_value(&e); ed.edit(|f| f.name = v) } />
                <span class="dirty-dot" class:on=move || ed.dirty.get() title="Cambios sin guardar"></span>
            </div>
            <div class="views" title="Ver el flujo como lienzo, como historia (pasos numerados por etapa) o por escenario (el camino de un caso, por sistema)">
                {[(Pane::Canvas, "Lienzo"), (Pane::Story, "Historia"), (Pane::Scenario, "Escenario")].into_iter().map(|(p, l)| view! {
                    <button class:on=move || ed.pane.get() == p || (p == Pane::Canvas && matches!(ed.pane.get(), Pane::Qa | Pane::Tables)) on:click=move |_| ed.pane.set(p)>{l}</button>
                }).collect_view()}
            </div>
            <span class="grow"></span>
            <crate::flow_panels::AddStep />
            <button class="btn ghost sm" class:on=move || ed.pane.get() == Pane::Qa title="Casos de prueba de este flujo: importar CSV, qué esperas y ejecutar" on:click=move |_| ed.toggle(Pane::Qa)>
                {move || format!("☰ Casos {}", ed.flow.with(|f| f.cases.len()))}
            </button>
            <Show when=move || ed.dirty.get()>
                <button class="btn sm" title="Guardar (Ctrl+S)" on:click=move |_| spawn_local(async move { if ed.save().await { a.toast("ok", "Flujo guardado") } })>"Guardar"</button>
            </Show>
            <crate::flow_panels::RunButton />
            <MoreMenu />
        </div>
    }
}

/// Riel de la izquierda: el explorador ocupa 52 px y se abre encima del lienzo sólo cuando lo pides.
#[component]
pub fn Rail() -> impl IntoView {
    let (a, ed) = (app(), ed());
    let peek = move |kind: &'static str| move |_| {
        let same = a.side_peek.get_untracked() && a.side_kind.get_untracked() == kind;
        a.side_kind.set(kind);
        a.side_peek.set(!same);
    };
    let on = move |kind: &'static str| move || a.side_peek.get() && a.side_kind.get() == kind;
    // El filtro que pone el riel es sólo para la capa: al cerrarla (o salir de Flujos) vuelve a «Todo».
    Effect::new(move |_| if !a.side_peek.get() { a.side_kind.set("todo") });
    on_cleanup(move || { a.side_peek.set(false); a.side_kind.set("todo") });
    view! {
        <nav class="frail" aria-label="Explorador">
            <button class:on=on("flujos") title="Flujos (Ctrl+B)" on:click=peek("flujos")><span>"⟿"</span><small>"Flujos"</small></button>
            <button class:on=on("peticiones") title="Peticiones: arrástralas al lienzo" on:click=peek("peticiones")><span>"☰"</span><small>"Peticiones"</small></button>
            <button class:on=move || ed.pane.get() == Pane::Tables title="Tablas de equivalencia" on:click=move |_| { a.side_peek.set(false); ed.toggle(Pane::Tables) }><span>"⇆"</span><small>"Tablas"</small></button>
            <button title="Variables del entorno (Ctrl+E)" on:click=move |_| a.modal.set(Some(Modal::Env(None)))><span>"{x}"</span><small>"Variables"</small></button>
        </nav>
    }
}

/// Lo que se usa de vez en cuando, fuera de la barra: un clic en «⋯».
#[component]
fn MoreMenu() -> impl IntoView {
    let ed = ed();
    let open = RwSignal::new(false);
    let pick = move |f: fn(Ed)| move |_| { open.set(false); f(ed) };
    fn del(ed: Ed) {
        if let Some(id) = ed.id.get_untracked() {
            let name = ed.flow.with_untracked(|f| f.name.clone());
            app().modal.set(Some(Modal::Confirm { text: format!("¿Borrar el flujo «{name}»? Se elimina el archivo flows/{id}.flow.json."), action: ConfirmAction::DeleteFlow(id) }));
        }
    }
    view! {
        <div class="pop-anchor">
            <button class="btn ghost sm" class:on=move || open.get() aria-label="Más opciones del flujo" aria-expanded=move || open.get().to_string() on:click=move |_| open.update(|o| *o = !*o)>"⋯"</button>
            {move || open.get().then(|| view! {
                <div class="fmenu" on:pointerdown=|e| e.stop_propagation()>
                    <button on:click=pick(|ed| ed.svc.set(true))>"▤ Servicios de la colección"<kbd>"S"</kbd></button>
                    <button on:click=pick(|ed| ed.travel(true))>"↶ Deshacer"<kbd>"Ctrl Z"</kbd></button>
                    <button on:click=pick(|ed| ed.travel(false))>"↷ Rehacer"<kbd>"Ctrl Y"</kbd></button>
                    <button on:click=pick(|ed| ed.fit())>"⊡ Encuadrar todo"</button>
                    <button class:hot=move || !ed.flow.with(|f| crate::flow_story::in_lanes(f) || martino_core::layout::in_system_lanes(f))
                        title="Acomoda cada paso en el carril de su etapa (Datos, Validar, Preparar, Enviar, Responder). Ctrl+Z deshace"
                        on:click=pick(|ed| ed.arrange(|f| martino_core::layout::arrange(f, crate::flow_story::LANE_W, H + 80.0)))>"⇶ Ordenar por etapa"</button>
                    <button title="Una fila por sistema (Martino, cada servicio que llama, Respuesta). Ctrl+Z deshace" on:click=pick(|ed| ed.arrange(martino_core::layout::arrange_systems))>"☰ Carriles por sistema"</button>
                    <hr />
                    <label title="Qué datos se ven debajo de cada nodo después de ejecutar">"Datos en los nodos"
                        <select class="in sm" on:change=move |e| ed.resp.set(match event_target_value(&e).as_str() { "todo" => "todo", "nada" => "nada", _ => "usado" })>
                            {[("usado", "lo usado"), ("todo", "todo"), ("nada", "ocultos")].into_iter().map(|(k, l)| view! { <option value=k selected=move || ed.resp.get() == k>{l}</option> }).collect_view()}
                        </select>
                    </label>
                    <label title="Compara la respuesta con el servicio global real"><input type="checkbox" prop:checked=move || ed.compare.get() on:change=move |e| ed.compare.set(event_target_checked(&e)) />"Comparar con el servicio global"</label>
                    <hr />
                    <button on:click=pick(|ed| { ed.sel.set(None); ed.code.set(true) })>"</> Ver como YAML o JSON"</button>
                    <button on:click=pick(|ed| { ed.sel.set(None); ed.code.set(false); ed.insp.set(true) })>"⚙ Ajustes del flujo"</button>
                    <hr />
                    <button class="danger" disabled=move || ed.id.get().is_none() on:click=pick(del)>"🗑 Borrar flujo"</button>
                </div>
            })}
        </div>
    }
}
