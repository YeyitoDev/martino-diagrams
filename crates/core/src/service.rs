//! Lo que muestra el panel de un Servicio: qué datos pide su petición y quién se los da.
use crate::flow::{Flow, Node};
use crate::interp::var_names;
use crate::model::{Pair, Request};

/// Variables de lo que de verdad se envía (URL, parámetros, cabeceras, auth y el body activo),
/// sin repetir y en orden de aparición.
pub fn sent_vars(r: &Request) -> Vec<String> {
    let on = |ps: &[Pair]| ps.iter().filter(|p| p.enabled).flat_map(|p| [p.name.clone(), p.value.clone()]).collect::<Vec<_>>();
    let mut texts = vec![r.url.clone()];
    texts.extend(on(&r.path_params));
    texts.extend(on(&r.params));
    texts.extend(on(&r.headers));
    match r.auth_mode.as_str() {
        "bearer" => texts.push(r.auth.token.clone()),
        "basic" => texts.extend([r.auth.username.clone(), r.auth.password.clone()]),
        _ => {}
    }
    match r.body_mode.as_str() {
        "form-urlencoded" => texts.extend(on(&r.body.form)),
        "multipart-form" => texts.extend(on(&r.body.multipart)),
        _ => texts.extend(r.body_text()),
    }
    let mut out: Vec<String> = vec![];
    for v in texts.iter().flat_map(|t| var_names(t)) {
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

/// Variables que algún paso deja al ejecutarse (Extraer, o «Guardar de la respuesta» de un servicio).
pub fn saved_vars(f: &Flow) -> impl Iterator<Item = (&Node, &Pair)> {
    f.nodes.iter().flat_map(|n| {
        let saved: &[Pair] = match n.kind.as_str() { "extract" => &n.vars, "request" => &n.save_vars, _ => &[] };
        saved.iter().filter(|p| p.enabled && !p.name.is_empty()).map(move |p| (n, p))
    })
}

/// Cuál de las variables del paso manda para `name`, como al ejecutar: la primera activa.
/// Si todas están apagadas, la primera (para poder volver a encenderla).
pub fn own_var(vars: &[Pair], name: &str) -> Option<usize> {
    vars.iter().position(|p| p.enabled && p.name == name).or_else(|| vars.iter().position(|p| p.name == name))
}

/// Separa las variables del paso: las que llenan un dato de `names` y el resto (sin perder repetidas).
pub fn split_vars(vars: &[Pair], names: &[String]) -> (Vec<Pair>, Vec<Pair>) {
    let own: Vec<usize> = names.iter().filter_map(|n| own_var(vars, n)).collect();
    let (a, b): (Vec<_>, Vec<_>) = vars.iter().cloned().enumerate().partition(|(i, _)| own.contains(i));
    (a.into_iter().map(|x| x.1).collect(), b.into_iter().map(|x| x.1).collect())
}

/// Une las líneas cortadas a mano de un párrafo; respeta líneas en blanco, listas, títulos y sangrías.
// shortcut: no entiende bloques de código sin sangría; usar un parser de Markdown si los docs los traen.
pub fn reflow(text: &str) -> String {
    let mut out: Vec<String> = vec![];
    for line in text.trim().lines().map(str::trim_end) {
        let starts = line.is_empty()
            || line.starts_with(|c: char| c.is_whitespace() || "-*#>|·•`".contains(c))
            || line.split_once(['.', ')']).is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        match out.last_mut().filter(|prev| !starts && !prev.is_empty()) {
            Some(prev) => *prev += &format!(" {line}"),
            None => out.push(line.into()),
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn off(name: &str, value: &str) -> Pair {
        Pair { enabled: false, ..Pair::new(name, value) }
    }

    #[test]
    fn pide_solo_lo_que_se_envia() {
        let mut r = Request { url: "{{base}}/c/{{cuenta}}?x={{base}}".into(), body_mode: "json".into(), auth_mode: "bearer".into(), ..Default::default() };
        r.headers = vec![Pair::new("Idempotency-Key", "{{ref}}"), off("X-Viejo", "{{apagada}}")];
        r.auth.token = "{{token}}".into();
        r.auth.password = "{{clave}}".into();
        r.body.json = r#"{"monto": {{monto}}, "ref": "{{ref}}"}"#.into();
        r.body.form = vec![Pair::new("f", "{{form}}")];
        assert_eq!(sent_vars(&r), ["base", "cuenta", "ref", "token", "monto"]);
        r.body_mode = "form-urlencoded".into();
        assert_eq!(sent_vars(&r), ["base", "cuenta", "ref", "token", "form"]);
        r.body_mode = "none".into();
        assert_eq!(sent_vars(&r), ["base", "cuenta", "ref", "token"], "sin body no se piden sus variables");
    }

    #[test]
    fn variables_que_dejan_los_pasos() {
        let node = |kind: &str, vars: Vec<Pair>, save_vars: Vec<Pair>| Node { kind: kind.into(), vars, save_vars, ..Default::default() };
        let f = Flow {
            nodes: vec![
                node("extract", vec![Pair::new("token", "login.response.t"), off("viejo", "x")], vec![]),
                node("request", vec![Pair::new("entra", "1")], vec![Pair::new("sale", "response.id")]),
            ],
            ..Default::default()
        };
        let names: Vec<_> = saved_vars(&f).map(|x| x.1.name.as_str()).collect();
        assert_eq!(names, ["token", "sale"], "ni las apagadas ni las que el servicio recibe");
    }

    #[test]
    fn manda_la_primera_activa_y_no_se_pierde_ninguna() {
        let vars = vec![off("monto", "1"), Pair::new("extra", "e"), Pair::new("monto", "2"), off("ref", "r")];
        assert_eq!(own_var(&vars, "monto"), Some(2));
        assert_eq!(own_var(&vars, "ref"), Some(3), "apagada, pero se puede volver a encender");
        assert_eq!(own_var(&vars, "nada"), None);
        let (own, rest) = split_vars(&vars, &["monto".into(), "ref".into()]);
        assert_eq!(own, [Pair::new("monto", "2"), off("ref", "r")]);
        assert_eq!(rest, [off("monto", "1"), Pair::new("extra", "e")]);
    }

    #[test]
    fn reflow_une_parrafos_y_respeta_listas() {
        assert_eq!(reflow("Congela el monto que el core de\ntarjetas exige.\n"), "Congela el monto que el core de tarjetas exige.");
        assert_eq!(reflow("Uno\ndos\n\nTres\n- a\n- b\n1. c"), "Uno dos\n\nTres\n- a\n- b\n1. c");
    }
}
