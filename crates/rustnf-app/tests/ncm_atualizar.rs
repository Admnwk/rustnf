// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ncm::atualizar` de ponta a ponta contra um portal local: a tabela mais nova e' gravada na pasta de notas e posta em
//! uso; a mesma de novo fica "em dia"; a parada programada nao grava nada. Arquivo de teste proprio: a troca da tabela
//! e' do processo inteiro.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use chrono::NaiveDate;
use rustnf::ncm;
use rustnf_app::ncm::{atualizar, caminho, carregar_da_pasta, Atualizacao, ErroAtualizacao};

/// Um portal local que responde `corpo` com 200 a cada conexao, `vezes` vezes.
fn portal(corpo: Vec<u8>, vezes: usize) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let endereco = format!("http://{}/json", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for _ in 0..vezes {
            let Ok((mut s, _)) = l.accept() else { return };
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let mut r = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                corpo.len()
            )
            .into_bytes();
            r.extend_from_slice(&corpo);
            let _ = s.write_all(&r);
        }
    });
    endereco
}

fn tabela_json(vigente: &str) -> Vec<u8> {
    format!(
        r#"{{"Data_Ultima_Atualizacao_NCM":"{vigente}","Ato":"Resolucao Gecex n 999/2027","Nomenclaturas":[
            {{"Codigo":"12","Descricao":"Sementes de teste.","Data_Inicio":"01/01/2020","Data_Fim":"31/12/9999"}},
            {{"Codigo":"1234.56.78","Descricao":"-- Grao novo de teste","Data_Inicio":"01/01/2020","Data_Fim":"31/12/9999"}}]}}"#
    )
    .into_bytes()
}

fn rodar<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

#[test]
fn a_mais_nova_e_gravada_e_posta_em_uso_e_a_parada_nao_grava() {
    let pasta = std::env::temp_dir().join(format!("rustnf-ncm-atualizar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    let p = pasta.to_string_lossy().to_string();
    let t = Duration::from_secs(5);
    let embutida = ncm::embutida().vigente_em();

    // parada programada: nada gravado, a embutida segue
    let parada = portal(br#"{"code":"PUCX-ER0014","message":"parada"}"#.to_vec(), 1);
    assert_eq!(
        rodar(atualizar(&p, &parada, t)),
        Err(ErroAtualizacao::Indisponivel)
    );
    assert!(!caminho(&pasta).exists());
    assert!(std::ptr::eq(ncm::tabela(), ncm::embutida()));

    // a mais nova: gravada como veio e em uso
    let corpo = tabela_json("Vigente em 01/03/2027");
    let url = portal(corpo.clone(), 2);
    let r = rodar(atualizar(&p, &url, t)).unwrap();
    assert_eq!(
        r,
        Atualizacao::Atualizada {
            de: embutida,
            para: NaiveDate::from_ymd_opt(2027, 3, 1).unwrap(),
            ato: "Resolucao Gecex n 999/2027".into(),
            folhas: 1,
        }
    );
    assert_eq!(std::fs::read(caminho(&pasta)).unwrap(), corpo);
    assert_eq!(
        ncm::tabela().vigente_em(),
        NaiveDate::from_ymd_opt(2027, 3, 1)
    );
    assert!(ncm::tabela().obter("12345678").is_some());

    // a mesma de novo: em dia, sem regravar
    let antes = std::fs::metadata(caminho(&pasta))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(
        rodar(atualizar(&p, &url, t)),
        Ok(Atualizacao::JaEmDia {
            vigente: NaiveDate::from_ymd_opt(2027, 3, 1)
        })
    );
    assert_eq!(
        std::fs::metadata(caminho(&pasta))
            .unwrap()
            .modified()
            .unwrap(),
        antes
    );
    // a gravada ja' esta em uso: carregar de novo nao troca
    assert_eq!(carregar_da_pasta(&p), Ok(false));

    // outro processo gravou uma mais nova (05/2027) depois que este carregou a dele: a de 04/2027, mais nova que a em
    // uso mas mais velha que a do disco, nao a apaga; a do disco passa a valer aqui
    let do_outro = tabela_json("Vigente em 01/05/2027");
    rustnf_app::atomico::gravar(&caminho(&pasta), &do_outro).unwrap();
    let abril = portal(tabela_json("Vigente em 01/04/2027"), 1);
    assert_eq!(
        rodar(atualizar(&p, &abril, t)),
        Ok(Atualizacao::JaEmDia {
            vigente: NaiveDate::from_ymd_opt(2027, 5, 1)
        })
    );
    assert_eq!(std::fs::read(caminho(&pasta)).unwrap(), do_outro);
    assert_eq!(
        ncm::tabela().vigente_em(),
        NaiveDate::from_ymd_opt(2027, 5, 1)
    );
    let _ = std::fs::remove_dir_all(&pasta);
}
