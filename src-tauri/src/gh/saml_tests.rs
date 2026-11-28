use super::saml::*;

fn load(name: &str) -> String {
    std::fs::read_to_string(format!("tests/fixtures/{name}")).expect("fixture")
}

#[test]
fn saml_403_names_the_org() {
    assert_eq!(
        map_403("acme", &load("saml_403.txt")),
        Http403::SamlRequired { org: "acme".into() }
    );
}

#[test]
fn other_403_is_forbidden() {
    assert_eq!(
        map_403("acme", &load("forbidden_403.txt")),
        Http403::Forbidden
    );
    assert_eq!(map_403("acme", ""), Http403::Forbidden);
}
