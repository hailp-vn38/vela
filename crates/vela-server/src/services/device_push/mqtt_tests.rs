use super::*;

fn login(url: &str) -> BrokerLogin<'_> {
    BrokerLogin {
        url,
        username: "vela-server",
        password: "broker-password",
        keepalive_seconds: 60,
    }
}

#[test]
fn mqtt_uses_plain_tcp_and_mqtts_uses_verified_rustls() {
    let _ = rumqttc::tokio_rustls::rustls::crypto::ring::default_provider().install_default();
    let plain = mqtt_options(&login("mqtt://broker.example.test:1883")).unwrap();
    assert_eq!(
        plain.broker().tcp_address(),
        Some(("broker.example.test", 1883))
    );
    assert!(matches!(plain.transport(), Transport::Tcp));

    let secure = mqtt_options(&login("mqtts://broker.example.test:8883")).unwrap();
    assert_eq!(
        secure.broker().tcp_address(),
        Some(("broker.example.test", 8883))
    );
    assert!(matches!(secure.transport(), Transport::Tls(_)));
}

#[test]
fn mqtt_options_accept_host_and_port_without_a_scheme() {
    let options = mqtt_options(&login("broker.example.test:1883")).unwrap();
    assert_eq!(
        options.broker().tcp_address(),
        Some(("broker.example.test", 1883))
    );
    assert!(matches!(options.transport(), Transport::Tcp));
}
