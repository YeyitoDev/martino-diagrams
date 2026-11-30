//! Panel de un Servicio: a quién llama, qué datos recibe (una fila por dato) y qué cambia sólo en este paso.
use crate::api;
use crate::flow_inspector::{col_paths, pairs_of};
use crate::flows::{ed, Ed};
use crate::state::app;
use crate::ui::{var_shown, var_source, KvTable, VarField};
use leptos::prelude::*;
use leptos::task::spawn_local;
use martino_core::flow::Node;
use martino_core::interp::{segments, value_to_text, var_names, Seg};
use martino_core::model::{Pair, Request, SentRequest};
use martino_core::service::{own_var, reflow, saved_vars, sent_vars, split_vars};
use martino_core::vars::VarSource;

/// De dónde sale `name` si el paso no lo llena, en el mismo orden que al ejecutar: (valor, de dónde, origen).
fn inherited(ed: Ed, r: &Request, name: &str) -> (String, String, VarSource) {
    if let Some(p) = r.vars_pre.iter().find(|p| p.enabled && p.name == name) {
        return (p.value.clone(), VarSource::Request.label().into(), VarSource::Request);
    }
    if let Some(by) = ed.flow.with(|f| saved_vars(f).find(|x| x.1.name == name).map(|x| x.0.name.clone())) {
        let v = ed.vars.with(|m| m.get(name).map(value_to_text));
        return (v.unwrap_or_else(|| "(sin ejecutar todavía)".into()), format!("la deja «{by}»"), VarSource::Flow);
    }
    let src = var_source(name);
    (var_shown(name), src.label().into(), src)
}

/// Origen final de un dato del servicio. `Missing` = saldría sin valor al ejecutar.
fn source(ed: Ed, n: &Node, r: &Request, name: &str) -> VarSource {
    let Some(own) = n.vars.iter().find(|p| p.enabled && p.name == name) else { return inherited(ed, r, name).2 };
    // Al ejecutar, el valor del paso no ve las variables propias de la petición.
    let used: Vec<VarSource> = var_names(&own.value).iter().map(|v| var_source(v)).collect();
    if used.contains(&VarSource::Missing) { VarSource::Missing } else { used.first().copied().unwrap_or(VarSource::Request) }
}

#[component]
pub fn ServiceEditor(id: String) -> impl IntoView {
    let (a, ed) = (app(), ed());
    let id = StoredValue::new(id);
    let node = Memo::new(move |_| ed.flow.with(|f| f.node(&id.get_value()).cloned()).unwrap_or_default());
    let saved: RwSignal<Option<Request>> = RwSignal::new(None);
    // Sólo cuando cambia la petición elegida (no con cada tecla en los datos del servicio).
    let target = Memo::new(move |_| (ed.flow.with(|f| f.collection.clone()), node.with(|n| n.req_ref.clone())));
    Effect::new(move |_| {
        let want = target.get();
        saved.set(None);
        if !want.1.is_empty() {
            spawn_local(async move {
                let r = api::get::<Request>(&format!("/api/request?collection={}&path={}", api::enc(&want.0), api::enc(&want.1))).await.ok();
                // Si eligieron otra petición mientras llegaba esta, se descarta.
                if target.get_untracked() == want {
                    saved.set(r);
                }
            });
        }
    });
    let req = Memo::new(move |_| node.with(|n| if n.req_ref.is_empty() { n.request.clone() } else { saved.get() }));
    let inline = Memo::new(move |_| node.with(|n| n.req_ref.is_empty() && n.request.is_some()));
    let names = Memo::new(move |_| req.with(|r| r.as_ref().map(sent_vars).unwrap_or_default()));
    let changing = RwSignal::new(false);
    let picking = move || changing.get() || node.with(|n| n.req_ref.is_empty() && n.request.is_none());
    let missing = move || req.with(|r| r.as_ref().map_or(0, |r| node.with(|n| names.with(|v| v.iter().filter(|k| source(ed, n, r, k) == VarSource::Missing).count()))));

    let title = move || req.get().map(|r| view! {
        <span class=format!("m m-{}", r.method.to_lowercase())>{r.method.to_uppercase()}</span>
        {(!r.id.is_empty()).then(|| view! { <span class="fn-id">{r.id.clone()}</span> })}
        <b class="grow">{if r.name.is_empty() { "Petición propia (cURL)".to_string() } else { r.name.clone() }}</b>
    });
    let url = move || req.get().map(|r| if inline.get() {
        view! { <textarea class="in mono" rows="2" spellcheck="false" aria-label="URL de la petición propia" prop:value=r.url.clone()
            on:change=move |e| { let v = event_target_value(&e).replace('\n', ""); ed.edit_node(&id.get_value(), move |n| if let Some(r) = n.request.as_mut() { r.url = v.trim().into() }) }></textarea> }.into_any()
    } else {
        // Cada variable pintada según de dónde sale; la URL sólo se corta después de `/`, `?`, `&` o `,`.
        let parts = segments(&r.url).into_iter().map(|s| match s {
            Seg::Text(t) => t.split_inclusive(['/', '?', '&', ',']).map(|p| view! { {p.to_string()}<wbr /> }).collect_view().into_any(),
            Seg::Var(n, raw) => view! { <span class=format!("ep-tok {}", node.with(|x| source(ed, x, &r, n)).css()) title=raw.to_string()>{n.to_string()}</span> }.into_any(),
        }).collect_view();
        view! { <div class="mono ep-url">{parts}</div> }.into_any()
    });
    let docs = move || req.with(|r| r.as_ref().map(|r| reflow(&r.docs)).filter(|d| !d.is_empty())).map(|d| view! {
        <details class="insp-more"><summary>"Documentación"</summary><p class="ep-docs">{d}</p></details>
    });
    let last = move || ed.steps.with(|s| s.get(&id.get_value()).cloned()).and_then(|st| {
        let sent: SentRequest = serde_json::from_value(st["sent"].clone()).ok().filter(|r: &SentRequest| !r.url.is_empty())?;
        let status = st["out"]["status"].as_u64().map(|s| format!(" → {s}")).unwrap_or_default();
        Some(view! {
            <details class="insp-more ep-sent">
                <summary>{format!("Última ejecución{status} · {} ms", st["ms"])}</summary>
                <pre class="code">{martino_core::model::raw_http(&sent, true)}</pre>
            </details>
        })
    });
    let curl = RwSignal::new(String::new());
    let use_curl = move |_| match martino_core::curl::parse_curl(&curl.get_untracked()) {
        Ok(r) => {
            ed.edit_node(&id.get_value(), move |n| { n.req_ref.clear(); n.request = Some(r) });
            curl.set(String::new());
            changing.set(false);
            a.toast("ok", "El servicio ahora usa ese cURL");
        }
        Err(e) => a.err(e),
    };
    let rest = Signal::derive(move || node.with(|n| names.with(|v| split_vars(&n.vars, v).1)));
    let set_rest = Callback::new(move |new: Vec<Pair>| ed.edit_node(&id.get_value(), move |n| {
        let mut all = names.with_untracked(|v| split_vars(&n.vars, v).0);
        all.extend(new);
        n.vars = all;
    }));
    let of = move |f: fn(&Request) -> Vec<Pair>| Signal::derive(move || req.with(|r| r.as_ref().map(f).unwrap_or_default().into_iter().filter(|p| p.enabled).collect::<Vec<_>>()));
    let body_text = move || req.with(|r| r.as_ref().and_then(|r| r.body_text())).filter(|t| !t.trim().is_empty());
    let count = |p: &[Pair]| p.iter().filter(|p| p.enabled && !p.name.is_empty()).count();
    let changed = move |f: fn(&Node) -> &Vec<Pair>| Signal::derive(move || node.with(|n| count(f(n))));
    view! {
        <h4>"Llama a"</h4>
        <div class="endpoint">
            <div class="row ep-head">
                {title}
                {move || (req.with(Option::is_none) && !picking()).then(|| view! { <span class="mono muted grow">{node.with(|n| n.req_ref.clone())}</span> })}
                <button class="btn ghost sm" class:on=picking title="Elegir otra petición o pegar un cURL" aria-expanded=move || picking().to_string() on:click=move |_| changing.update(|c| *c = !*c)>"Cambiar ▾"</button>
            </div>
            <Show when=picking>
                <select class="in" aria-label="Petición que llama el servicio" prop:value=move || node.with(|n| n.req_ref.clone())
                    on:change=move |e| { let v = event_target_value(&e); ed.edit_node(&id.get_value(), move |n| n.req_ref = v); changing.set(false) }>
                    <option value="">{move || if node.with(|n| n.request.is_some()) { "— petición propia (cURL) —" } else { "— elige una petición —" }}</option>
                    {move || col_paths(ed).into_iter().map(|(p, name)| { let on = p.clone(); view! { <option value=p.clone() selected=move || node.with(|n| n.req_ref == on)>{format!("{name}  ·  {p}")}</option> } }).collect_view()}
                </select>
                <textarea class="in mono" rows="3" aria-label="cURL para este servicio" placeholder="…o pega un cURL: curl -X POST https://… -d '{…}'" prop:value=move || curl.get() on:input=move |e| curl.set(event_target_value(&e))></textarea>
                <button class="btn sm" disabled=move || curl.with(|c| c.trim().is_empty()) on:click=use_curl>"Usar este cURL"</button>
            </Show>
            {url}
            {docs}
            <button class="btn primary sm" title="Envía sólo este servicio con los datos de la última ejecución" disabled=move || req.with(Option::is_none) on:click=move |_| ed.run_node(id.get_value())>"▶ Enviar este paso"</button>
        </div>

        <h4 class="din-h">"Datos que recibe"
            {move || match missing() { 0 => None, 1 => Some("falta 1".to_string()), n => Some(format!("faltan {n}")) }.map(|t| view! { <span class="chip err">{t}</span> })}
        </h4>
        {move || (req.with(Option::is_some) && names.with(Vec::is_empty)).then(|| view! { <p class="muted">"Esta petición no usa variables."</p> })}
        <div class="din-list">
            <For each=move || names.get() key=|n| n.clone() let:name><DataRow id=id req=req node=node name=name /></For>
        </div>
        {input_chips(ed, id, names)}

        <div class="folds">
            <Fold title="Otras variables" count=Signal::derive(move || rest.with(|p| count(p))) note=Signal::derive(String::new)>
                <p class="muted">"Las que la petición no usa directamente (por ejemplo, dentro de otra variable)."</p>
                <KvTable pairs=rest on_change=set_rest key_ph="variable" val_ph="{{entrada.campo}}" />
            </Fold>
            <Fold title="Query" count=changed(|n| &n.query_overrides) note=from_request(of(|r| r.params.clone()))>
                {base_rows(of(|r| r.params.clone()))}
                {pairs_of(id.get_value(), |n| n.query_overrides.clone(), |n, v| n.query_overrides = v, "parámetro", "valor")}
            </Fold>
            <Fold title="Headers" count=changed(|n| &n.header_overrides) note=from_request(of(|r| r.headers.clone()))>
                {base_rows(of(|r| r.headers.clone()))}
                {pairs_of(id.get_value(), |n| n.header_overrides.clone(), |n, v| n.header_overrides = v, "header", "valor")}
            </Fold>
            <Fold title="Body" count=changed(|n| &n.body_overrides) note=Signal::derive(move || req.with(|r| r.as_ref().map(|r| r.body_mode.clone())).filter(|m| m != "none").unwrap_or_default())>
                {move || body_text().map(|t| view! { <pre class="code base-body">{t}</pre> })}
                {base_rows(of(|r| match r.body_mode.as_str() { "form-urlencoded" => r.body.form.clone(), "multipart-form" => r.body.multipart.clone(), _ => vec![] }))}
                <p class="muted">"Para cambiar un campo sólo en este paso: ruta → valor."</p>
                {pairs_of(id.get_value(), |n| n.body_overrides.clone(), |n, v| n.body_overrides = v, "cliente.id", "{{entrada.id}}")}
            </Fold>
            <Fold title="Guardar de la respuesta" count=changed(|n| &n.save_vars) note=Signal::derive(String::new)>
                <p class="muted">"Deja un valor en una variable del flujo: "<span class="mono">"response.x"</span>", "<span class="mono">"status"</span>" o "<span class="mono">"headers.x"</span>"."</p>
                {pairs_of(id.get_value(), |n| n.save_vars.clone(), |n, v| n.save_vars = v, "variable", "response.id")}
            </Fold>
            {last}
        </div>
    }
}

/// Un dato que pide la petición. Si lo llena el paso, se edita aquí; si no, se ve de dónde sale.
#[component]
fn DataRow(id: StoredValue<String>, req: Memo<Option<Request>>, node: Memo<Node>, name: String) -> impl IntoView {
    let ed = ed();
    // `{{entrada.x}}`, `{{$timestamp}}`, `{{tabla…}}`: ya dicen de dónde salen, no se llenan por nombre.
    let is_ref = name.starts_with('$') || name.contains(['.', '[']);
    let title = name.clone();
    let name = StoredValue::new(name);
    let own = Memo::new(move |_| node.with(|n| name.with_value(|k| own_var(&n.vars, k)).map(|i| n.vars[i].clone())));
    let base = Memo::new(move |_| req.with(|r| r.as_ref().map(|r| name.with_value(|k| inherited(ed, r, k)))).unwrap_or((String::new(), String::new(), VarSource::Missing)));
    let missing = move || req.with(|r| r.as_ref().is_some_and(|r| node.with(|n| name.with_value(|k| source(ed, n, r, k))) == VarSource::Missing));
    // Si falta, el campo ya está abierto; así no pierde el foco cuando la primera tecla crea la variable.
    let editing = Memo::new(move |_| own.with(Option::is_some) || (!is_ref && base.with(|b| b.2 == VarSource::Missing)));
    let edit = move |f: Box<dyn FnOnce(&mut Vec<Pair>, Option<usize>, String)>| {
        let k = name.get_value();
        ed.edit_node(&id.get_value(), move |n| { let i = own_var(&n.vars, &k); f(&mut n.vars, i, k) });
    };
    let set = move |v: String| edit(Box::new(move |vars, i, k| match i { Some(i) => vars[i].value = v, None => vars.push(Pair::new(k, v)) }));
    let note = move || {
        let (value, from, src) = base.get();
        let inherits = if src == VarSource::Missing { "no hay otro valor".to_string() } else { format!("se usa {value} ({from})") };
        match own.get() {
            None => missing().then(|| "Falta: escribe un valor o usa {{entrada.campo}}".to_string()),
            Some(p) if !p.enabled => Some(format!("Apagado: {inherits}")),
            Some(p) if p.value.is_empty() => Some("Se envía vacío".into()),
            Some(_) => missing().then(|| "Usa una variable que no existe".into()),
        }
    };
    view! {
        <div class="din" class:bad=missing class:off=move || own.with(|p| p.as_ref().is_some_and(|p| !p.enabled))>
            {move || if editing.get() {
                view! {
                    <label class="din-l">
                        <span class="mono din-k" title=title.clone()>{title.clone()}</span>
                        <div class="din-v">
                            <VarField value=Signal::derive(move || own.get().map(|p| p.value).unwrap_or_default()) on_input=set />
                            {move || note().map(|t| view! { <small>{t}</small> })}
                        </div>
                    </label>
                    {move || own.get().map(|p| view! {
                        <input type="checkbox" aria-label="Usar este valor" title="Usar este valor; apagado, se usa el heredado" prop:checked=p.enabled
                            on:change=move |e| { let c = event_target_checked(&e); edit(Box::new(move |vars, i, _| if let Some(i) = i { vars[i].enabled = c })) } />
                        <button class="btn ghost sm" aria-label="Quitar este valor" title="Quitar: vuelve al valor heredado"
                            on:click=move |_| edit(Box::new(|vars, i, _| if let Some(i) = i { vars.remove(i); }))>"×"</button>
                    })}
                }.into_any()
            } else {
                view! {
                    <div class="din-l">
                        <span class="mono din-k" title=title.clone()>{title.clone()}</span>
                        {move || { let (value, from, src) = base.get(); view! {
                            <div class="din-v din-ro"><span class="mono" title=value.clone()>{value.clone()}</span><small class=src.css()>{from}</small></div>
                        } }}
                    </div>
                    {(!is_ref).then(|| view! {
                        <button class="btn ghost sm" aria-label="Cambiar sólo en este paso" title="Cambiar sólo en este paso" on:click=move |_| set(String::new())>"✎"</button>
                    })}
                }.into_any()
            }}
        </div>
    }
}

/// Sección plegada: cuántos valores cambia este paso y, al lado, qué trae ya la petición.
#[component]
fn Fold(title: &'static str, count: Signal<usize>, note: Signal<String>, children: Children) -> impl IntoView {
    view! {
        <details class="insp-more">
            <summary>{title}{move || (count.get() > 0).then(|| view! { <span class="tab-n">{count.get()}</span> })}<span class="fold-n">{note}</span></summary>
            <div class="fold-b">{children()}</div>
        </details>
    }
}

fn from_request(pairs: Signal<Vec<Pair>>) -> Signal<String> {
    Signal::derive(move || match pairs.with(Vec::len) { 0 => String::new(), n => format!("{n} de la petición") })
}

/// Lo que ya trae la petición: sólo lectura.
fn base_rows(pairs: Signal<Vec<Pair>>) -> impl IntoView {
    move || pairs.get().into_iter().map(|p| view! { <div class="base-row mono"><span>{p.name}</span><span>{p.value}</span></div> }).collect_view()
}

/// Datos sin llenar que se llaman igual que un campo de la Entrada: un clic los conecta.
fn input_chips(ed: Ed, id: StoredValue<String>, names: Memo<Vec<String>>) -> impl IntoView {
    let free = move || ed.flow.with(|f| {
        let (Some(inp), Some(n)) = (f.input_node(), f.node(&id.get_value())) else { return vec![] };
        let fields = inp.data.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();
        fields.into_iter().filter(|k| names.with(|v| v.contains(k)) && own_var(&n.vars, k).is_none()).map(|k| (format!("{{{{{}.{k}}}}}", inp.key), k)).collect::<Vec<_>>()
    });
    move || {
        let list = free();
        (!list.is_empty()).then(|| view! {
            <div class="in-chips"><span class="muted">"Tomar de la Entrada:"</span>
                {list.into_iter().map(|(r, k)| { let (r2, k2) = (r.clone(), k.clone()); view! {
                    <button class="chip v-flow" title=format!("Llena {k} con {r}")
                        on:click=move |_| { let (r, k) = (r2.clone(), k2.clone()); ed.edit_node(&id.get_value(), move |n| n.vars.push(Pair::new(&k, &r))) }>{format!("＋ {k}")}</button>
                } }).collect_view()}
            </div>
        })
    }
}
