# App Android: Nota no Bolso

No celular o app se chama **Nota no Bolso**. O pacote segue `io.github.admnwk.rustnf`: a versao nova instala por
cima da 0.24.0, sem perder nada.

O app roda o rustnf no proprio celular: a tela e' Kotlin com Jetpack Compose e o motor e' a mesma camada de
aplicacao da CLI e da janela, compilada para o Android e chamada pelo UniFFI (crate `uniffi`).
Nao ha servidor nem pareamento com computador. O publico e' quem emite pelo celular (MEI e autonomos); a primeira
versao cuida so' da NFS-e.

Estado: primeira versao publicada na 0.24.0. O app cadastra a empresa (MEI, serie e numero da proxima
nota, producao restrita por padrao), importa o certificado A1 (a senha fica cifrada com uma chave do Android
Keystore e o arquivo so' na pasta privada do app, sem copia na nuvem), testa a conexao com o SEFIN e emite a NFS-e.
Quem nao marca "Guardar a senha neste aparelho" digita a senha a cada uso; ela nao fica salva.

Quem guarda a senha pode ligar, em Certificado, "Pedir a digital ou o PIN do celular para emitir e cancelar". A senha passa a ser
cifrada por uma chave do Android Keystore que so' abre nos segundos seguintes a identificacao do titular do aparelho: nem o proprio
app a le antes disso. Cadastrar outra digital nao muda nada; tirar a trava de tela apaga a chave, e o app volta a pedir a senha.

O app emite para os tres regimes. O MEI nao informa mais nada. A ME/EPP escolhe, em "Sua empresa", como o Simples apura
os tributos e informa o percentual aproximado deles; quem nao e' optante informa o percentual federal, estadual ou
municipal: sem isso a Sefin recusa a nota (E0166, E0712 e E0713), e o app diz o que falta antes de enviar. Fora do MEI,
"O cliente retem o ISS" poe a retencao na nota (pede o CPF ou o CNPJ do cliente; na ME/EPP que apura o ISS pelo Simples,
tambem a aliquota do ISS em "Sua empresa"), e a confirmacao diz quem recolhe o ISS.

Cada ambiente e cada serie tem a sua numeracao: ao trocar o ambiente, a tela mostra o proximo numero daquele ambiente.
A nota autorizada salva o cliente e o servico (pode desmarcar): na nota seguinte, "Escolher cliente salvo" e
"Escolher servico salvo" preenchem os campos, e a lixeira tira da lista. Os salvos ficam no aparelho e valem nos
dois ambientes (o cliente salvo no teste segue na producao).

Quem nao sabe os codigos procura pelo nome: "Procurar o municipio pelo nome" (sem acento, com a UF se quiser:
`uberaba mg`) e "Procurar o codigo pelo tipo de servico" (uma palavra da Lista Nacional de Servicos: `cabeleireiro`,
`limpeza`). Com o codigo completo, o nome da cidade ou a descricao oficial do servico aparece embaixo do campo, para
conferir. CNPJ, CPF, codigo do servico e valor ganham mascara enquanto se digita (`11.222.333/0001-81`, `14.01.01`,
`1.234,50`); o que vai para a nota continua so' os digitos.

Na nota que vale, em "Notas emitidas": "Corrigir" abre Emitir com os dados dela para editar e emite a nota que a
substitui (com o motivo da substituicao; autorizada a nova, a antiga deixa de valer) e "Cancelar a nota" pede o motivo
e a justificativa. Sem resposta da Receita ao cancelamento, "Conferir o cancelamento" pergunta a ela antes de pedir de
novo. "Nova nota com estes dados" comeca uma nota nova igual a qualquer outra da lista.

A nota que substitui mantem a data de competencia da original. Quando a original e' de MEI, a Sefin tambem nao deixa
mudar o valor do servico nem o cliente identificado (regra E0061): o app trava esses dois campos e diz que, para
corrigi-los, o caminho e' cancelar a nota e emitir outra.

Para o MEI, a tela inicial mostra o faturamento do ano contra o teto (LC 123/2006, art. 18-A; R$ 81 mil em 2026,
R$ 110 mil em 2027 e R$ 140 mil de 2028 em diante pela LC 238/2026), pela competencia das notas que valem neste
aparelho, com aviso perto do teto e acima dele. O que foi faturado sem nota ou por outro emissor nao entra na soma.

"Notas de todo mes", na tela inicial, guarda o servico que se presta todo mes ao mesmo cliente: o cliente, o codigo,
a descricao, o valor (vazio = "valor a confirmar", perguntado na hora) e o dia do mes. O app avisa no dia: no proximo
dia util se o dia cair em sabado, domingo ou feriado nacional, sem passar do mes (dia 31 num sabado avisa na sexta 30);
no mes mais curto, o dia 29 a 31 vale o ultimo dia. Tocar no aviso abre Emitir preenchido: a nota nunca sai sozinha.
A nota do mes conta como feita quando sai por ali, quando a pessoa toca "Ja fiz a deste mes" ou quando a lista do
aparelho tem uma nota que vale, com a competencia do mes, para o mesmo CPF ou CNPJ (so' se esse cliente tiver uma nota
mensal so'). A nota de teste nao faz o mes na producao, e a cancelada deixa de faze-lo. "Repetir todo mes", numa nota emitida, comeca a nota mensal com os dados dela. O aviso vem de um alarme do
sistema entre 9h e 12h, reagendado a cada dia e depois de reiniciar o aparelho; no Android 13 ou mais novo o app pede a
permissao de avisar ao salvar a primeira nota mensal (sem ela, as que faltam aparecem na tela inicial). Feriado
estadual e municipal nao entram.

"Enviar o mes ao contador", em "Notas emitidas", monta um ZIP com os XML, os eventos e a lista das notas do mes (pela
competencia) e o entrega ao app que a pessoa escolher.

"Notas emitidas", na tela inicial, lista as notas do ambiente em uso. Tocar numa nota abre o resumo e as acoes:
enviar o DANFSe em PDF (WhatsApp, e-mail...), ver o PDF e enviar o XML. O PDF sai na hora, da biblioteca (com a
marca d'agua quando cancelada ou substituida); para o outro app vai uma copia com nome legivel em
`cache/compartilhar/`, entregue pelo `FileProvider` (`res/xml/arquivos.xml` so' expoe essa pasta).

Sem resposta da Sefin, a nota fica PENDENTE: o pedido congelado (numero da DPS, data e hora de emissao, dados) em
`notas/<ambiente>/pendente.json`. "Tentar de novo" reenvia o mesmo pedido, e a Sefin devolve a nota se a primeira
tentativa tiver chegado; "Desistir desta nota" apaga a pendente, e a proxima nota usa o mesmo numero. Enquanto houver
pendente, outra nota nao e' emitida. A versao para a Play Store vem nas proximas etapas.

## Instalar

1. Na [versao mais recente](https://github.com/Admnwk/rustnf/releases/latest), baixe o
   `rustnf-vX.Y.Z-android-arm64.apk` (celulares com Android 8 ou mais novo).
2. Confira o SHA-256 com o `SHA256SUMS.txt` da mesma release (e, se quiser, o atestado:
   `gh attestation verify <arquivo> --repo Admnwk/rustnf`).
3. Abra o `.apk` no celular e permita a instalacao pelo aplicativo que o abriu (Arquivos ou o navegador): o Android
   pede isso para app de fora da Play Store.
4. No app: Empresa, Certificado (escolha o `.pfx` com toque longo e "Selecionar") e emita primeiro na producao
   restrita, que nao tem valor fiscal.

Cada versao do APK e' assinada com a mesma chave do projeto: a versao nova instala por cima da anterior, sem perder
a empresa, o certificado, as notas nem os clientes e servicos salvos.

## Pecas

- `crates/rustnf-ffi`: biblioteca `cdylib` com as funcoes expostas ao Kotlin (`#[uniffi::export]`) e o binario
  `uniffi-bindgen`, que gera as ligacoes Kotlin a partir da biblioteca compilada.
- `android/`: projeto Gradle (AGP 9, `minSdk` 26, `targetSdk` 36) para `arm64-v8a` (celulares) e `x86_64`
  (emulador). As ligacoes geradas e as bibliotecas `.so` nao vao para o git: o `construir.ps1` as produz.

## Como compilar

Precisa de: Android SDK (plataforma 37.2), NDK r28 ou mais novo, JDK 17, PowerShell 7, os alvos Rust e o
`cargo-ndk`:

```
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk
```

Variaveis de ambiente: `ANDROID_HOME`, `ANDROID_NDK_HOME`, `JAVA_HOME`. O OpenSSL e' compilado a partir do fonte
(exige perl e make); para usar um OpenSSL 3 ou 4 estatico ja compilado para o Android, aponte
`AARCH64_LINUX_ANDROID_OPENSSL_DIR` e `X86_64_LINUX_ANDROID_OPENSSL_DIR` para ele.

```
pwsh android/construir.ps1                 # os dois alvos e o APK de depuracao
pwsh android/construir.ps1 -Abis x86_64    # so' o emulador
```

O APK sai em `android/app/build/outputs/apk/debug/app-debug.apk`. As bibliotecas nativas saem alinhadas em
16 KB (exigencia do Android 15 e da Play Store), o que se confere com
`zipalign -c -P 16 -v 4 app-debug.apk`.

A versao do app (`versionName`) e' a do workspace Rust, lida do `Cargo.toml` da raiz; o `versionCode` sai dela
(0.23.1 vira 23001).

Versao publicada: `pwsh android/construir.ps1 -Abis arm64-v8a -Release` monta o APK assinado em
`android/app/build/outputs/apk/release/app-release.apk`, com a chave em `RUSTNF_ANDROID_KEYSTORE` (PKCS12) e a senha
em `RUSTNF_ANDROID_KEYSTORE_SENHA` (alias em `RUSTNF_ANDROID_CHAVE`, padrao `rustnf`).

## Integracao continua

O job `android` do CI faz o mesmo em Linux em cada PR e no `main`: instala o NDK e o `cargo-ndk`, roda o `construir.ps1`
(OpenSSL compilado do fonte), confere o alinhamento de 16 KB e guarda o APK de depuracao como artefato da execucao
(`rustnf-android-debug`).
Na tag de versao, o fluxo de release monta o APK assinado com a chave do projeto (segredos do repositorio), confere a
assinatura e o alinhamento e o publica junto dos outros arquivos.
