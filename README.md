# rustnf

Emissor aberto de notas fiscais eletrônicas, escrito em Rust: **NFS-e** do padrão nacional (Sefin Nacional / ADN),
**NF-e** (modelo 55) e **NFC-e** (modelo 65), com as SEFAZ. Tem um programa para Windows (`rustnf-gui`), um
binário (`rustnf`) com **linha de comando**, **API HTTP** e **servidor MCP** no mesmo executável e um **app Android**
que emite a NFS-e pelo celular; por baixo, uma biblioteca.

## Baixar e emitir

Para emitir notas pelo programa para Windows, sem escrever código:

1. Baixe o `.zip` para Windows da [versão mais recente](https://github.com/Admnwk/rustnf/releases/latest),
   descompacte e abra o `rustnf-gui.exe`. Não há instalador.
2. Tenha à mão o certificado A1 da empresa (o arquivo `.pfx`) e a senha dele.
3. Siga o **[Primeiro uso](docs/PRIMEIRO_USO.md)**: configurar, emitir em teste (sem valor fiscal) e só depois passar
   para produção.

No celular (Android 8 ou mais novo), o `.apk` da mesma página instala o app **Nota no Bolso**, que emite a NFS-e: veja [App Android](docs/ANDROID.md).

O resto deste arquivo é a referência completa: cada comando, a configuração, a API e o que foi conferido.

> **Aviso: este projeto NÃO é software oficial** da Receita Federal, do Comitê Gestor da NFS-e, de qualquer
> prefeitura nem de qualquer Secretaria da Fazenda. Ele segue a documentação pública (fontes em `docs/FONTES.md`); a
> responsabilidade pelo uso em produção é de quem o opera. Emitir, cancelar ou manifestar nota em produção tem efeito
> fiscal. Teste antes na produção restrita (NFS-e) ou em homologação (NF-e).

## Feito com

* **Programa para Windows:** telas em [GPUI](https://crates.io/crates/gpui) 0.3, o framework de interface
  da Zed Industries, com os componentes do [gpui-kit](https://crates.io/crates/gpui-kit) 1.0 (Longbridge).
* **App Android (Nota no Bolso):** telas em Kotlin com Jetpack Compose e Material 3; o motor em Rust chega ao app
  pelo [UniFFI](https://crates.io/crates/uniffi).
* **Motor:** o mesmo código Rust na biblioteca, na linha de comando, na API HTTP, no MCP, no programa para Windows e
  no app; só as telas mudam.

## Novidades da 0.69, da 0.68, da 0.67, da 0.66, da 0.65, da 0.64, da 0.63, da 0.62, da 0.61, da 0.60, da 0.59, da 0.58, da 0.57, da 0.56, da 0.55, da 0.54, da 0.53, da 0.52, da 0.51, da 0.50, da 0.49 e da 0.48

* **0.69.0: empresa com letras no CNPJ emite NF-e e NFC-e.** O programa recusava a chave de acesso antes do envio. A NFS-e para cliente do exterior diz o que falta antes de
  ir à Sefin, e a nota de serviço emitida no primeiro minuto do dia não é mais recusada.
* **0.68.0: trocar de empresa, de pasta ou de cliente no meio não mistura os dois.** No programa para Windows, o produto novo do Caixa fica na empresa dele, o aviso da
  última venda diz como ela acabou, e a importação só grava o arquivo conferido. O telefone com o código do país vai inteiro para a nota.
* **0.67.0: o que a SEFAZ e a Sefin registraram não se perde quando a lista de notas some.** A nota autorizada e o cancelamento ficam guardados na pasta, e refazer a lista
  os encontra. Emitir a NF-e ou a venda do Caixa não passa mais por cima do rascunho de outra venda, e a exportação avisa quando uma nota não diz se é de teste.
* **0.66.0: você escolhe com qual rascunho ficar.** Se a pasta de notas já tem outro rascunho, o programa para Windows avisa e mostra dois botões, em vez de gravar por
  cima dele. Uma venda da Stripe que você está resolvendo não vira segunda nota, e no celular o aviso de nota mensal não fecha mais o que você está preenchendo.
* **0.65.0: o rascunho não some nem volta sozinho.** Se a pasta de notas não deixa guardar o que você digitou, o programa para Windows avisa antes de fechar. O que você
  apagou, ou já virou nota, não reaparece, e mudar a pasta de notas leva junto o que está aberto na tela.
* **0.64.0: a nota sai pela empresa certa, uma vez só.** Se você troca de empresa e a pasta da anterior não deixa guardar o que estava digitado, a troca espera você
  decidir, em vez de levar a nota de uma para a outra. Os diálogos de cancelar, corrigir e inutilizar ficam com a empresa em que foram abertos, e a nota substituída não
  volta a valer quando a lista é refeita.
* **0.63.0: valor digitado com ponto vale o que está escrito.** "12.50" virava R$ 1.250,00 em vários campos, e a quantidade "1.500" virava 1,5. Se você digita com
  ponto, confira as notas que já emitiu. A versão também conserta a troca de empresa com a tela aberta, o clique repetido, a nota repetida e o que se perdia ao fechar
  a janela. Pela API, outra chave de idempotência agora é outra venda.
* **0.62.3: a pasta de notas em rede, pendrive ou HD externo que some por um instante não é mais lida como pasta nova.** Antes a lista de NF-e e NFC-e podia
  encolher, e a mesma venda podia sair em duas notas. Agora o programa confere se a pasta responde e, se não, para com aviso.
* **0.62.2: a empresa sem inscrição estadual do Rio Grande do Sul emite pela SEFAZ-RS.** A SVRS recusava a nota dela. A nota emitida antes de a empresa tirar a
  inscrição se consulta e se cancela onde foi autorizada.
* **0.62.1: a nota de um ambiente não se consulta nem se cancela com a configuração no outro.** Consultar uma nota de produção com o programa em homologação
  respondia que ela não tinha chegado e podia ser reenviada. Agora o programa avisa de que ambiente a nota é, antes de enviar.
* **0.62.0: a devolução de compra leva o IBS/CBS pelo regime do fornecedor.** É o que a NT 2026.005 manda desde 14/12/2026. Antes a devolução certa era recusada
  quando os regimes são diferentes: empresa do regime normal que devolve compra do Simples, ou o contrário. O pedido em JSON ganhou o campo
  `itens[].fornecimento`. As telas não emitem devolução e não mudam.
* **0.61.2: o pedido em JSON da NF-e com um campo na forma errada é recusado, com o nome do campo.** Antes o valor podia sumir da nota sem aviso: a nota
  referenciada, uma duplicata ou o FCP do DIFAL. Quem emite pelas telas não era atingido.
* **0.61.1: a partir de 01/01/2027 a nota destaca as alíquotas reais do IBS (0,1%) e da CBS (10,4%).** É a orientação da Receita Federal e do
  Comitê Gestor do IBS de 23/12/2026 para a empresa do regime normal. Até 28/02/2027 o destaque ainda é teste: não entra no total nem se
  recolhe. O Simples sem a opção pelo regime regular segue sem destacar. **Atualize antes da primeira nota de janeiro.**
* **0.61.0: consertos de uma varredura atrás de defeitos.** A nota que a SEFAZ autorizou e a pasta não gravou não vira mais erro (quem repetia a
  venda fazia a segunda nota); a chave de idempotência segura a venda mesmo se o programa cai no meio; o pedido conferido para uma empresa não sai
  por outra; e valores com muitos zeros depois da vírgula não mudam mais o total. A lista inteira está no [CHANGELOG](CHANGELOG.md).
* **0.60.0: o pedido conferido no ambiente de testes não sai mais em produção.** Quem trocava a configuração com um pedido do assistente à espera
  confirmava uma nota de teste, e ela saía valendo; agora a confirmação é recusada. E um `rustnf serve` só atende várias empresas, cada uma com o
  seu certificado, a sua numeração e os seus tokens: veja [Vários emissores no mesmo servidor](#vários-emissores-no-mesmo-servidor).
* **0.59.1: em AC, BA e SP o programa não manda mais inutilizar número**, que acabou nesses estados em novembro de 2026: a nota trocada por um
  EPEC e que a SEFAZ não tem sai da lista no segundo Retomar, 1 hora depois do primeiro. A 0.59.0 não saiu como release; o que ela trazia está aqui.
* **0.59.0: a API e o assistente de IA respondem quanto a empresa faturou no mês.** Listam as notas, somam o mês, entregam o pacote do contador
  e dizem até quando vale o certificado; o contrato em OpenAPI gera o cliente na sua linguagem. O pedido em JSON aceita o preço da etiqueta e
  calcula o troco. No programa para Windows, a venda da nota sem resposta sai pelo EPEC no lugar dela, e o Simples no regime regular do IBS e da
  CBS destaca os dois. O Android pede a digital ou o PIN antes de emitir. O programa para Linux volta a abrir no Debian 12 e no Ubuntu 22.04 em
  diante. Detalhes no CHANGELOG.
* **0.58.0: a carta de correção cuja resposta se perde não prende mais as seguintes.** O programa busca a carta que a SEFAZ registrou, guarda na
  pasta e mostra o texto dela, para juntar as correções e enviar de novo. O comprovante de entrega, igual. "Conferir na SEFAZ" guarda os eventos que
  faltavam na pasta. Some o aviso da rejeição 1022 na NF-e do Simples, que não se aplicava.
* **0.57.0: a classificação do IBS/CBS de um produto não passa mais para outro NCM.** Trocado o NCM ou o código na Nova NF-e, a que veio com o
  produto sai, e a conferência diz qual saiu. A partir de 01/03/2027, a lista, a planilha e os totais mostram o que o cliente paga, com o IBS, a
  CBS e o Imposto Seletivo. O pedido em JSON do regime normal sem o IBS e a CBS ganhou um aviso antes do envio.
* **0.56.1: um erro 404 da rede não vale mais como "a NFS-e não existe".** A resposta de um proxy ou antivírus, no lugar da Sefin, podia levar a
  emitir a nota outra vez. Só a resposta da própria Sefin prova que ela não existe.
* **0.56.0: o IBS e a CBS da empresa do regime normal no programa para Windows.** A Nova NF-e e o Caixa calculam os dois para o CRT 3
  com inscrição estadual; sem eles, a SEFAZ recusa a nota em homologação (rejeição 1115). A partir de 01/03/2027, o preço no Caixa é
  o da etiqueta, já com os dois, e na Nova NF-e eles somam por fora. O preço mudado em Produtos vale assim que a tela se abre.
  Detalhes no CHANGELOG.
* **0.55.0: o Imposto Seletivo no programa para Windows.** Quem vende bebida alcoólica, refrigerante, cigarro, veículo ou outro
  produto da lista responde no cartão do produto se compra pronto e revende ou se fabrica, e já pode deixar a resposta guardada em
  Produtos. A partir de 15/03/2027 a SEFAZ recusa a NF-e sem essa informação (rejeição 1013), inclusive a de quem só revende: o
  programa recusa antes do envio, na mesma data. Detalhes no CHANGELOG.
* **0.54.1: o DANFE da NF-e mostra o frete mesmo sem transportadora.** Vale para a entrega própria e para o cliente que busca. O XML não
  muda: gere o PDF de novo. Detalhes no CHANGELOG.
* **0.54.0: emissões ao mesmo tempo não disputam mais o número, e a nota de serviço cancelada não passa por emitida.** Na mesma
  pasta de notas, a segunda NF-e, NFC-e ou EPEC sai com o número seguinte em vez de ser recusada. A NFS-e que já existia na
  Sefin e está cancelada, também pelo fisco, volta com aviso de que a nota do pedido não foi emitida. Em
  produção, o rustnf só envia nota a endereço do governo (`.gov.br`). Detalhes no CHANGELOG.
* **0.53.0: as alíquotas do IBS e da CBS até 28/02/2027, a NF-e do EPEC recusada tem conserto e a nota de serviço sem resposta
  fica anotada.** A SEFAZ aceita as alíquotas de 2026 e de 2027 até 28/02/2027 (NT 2025.002 v1.62), e a tabela cClassTrib é a
  v1.80. A NF-e emitida pelo EPEC que a SEFAZ da UF recusa se corrige com a mesma chave, sem repetir a venda. A nota de serviço
  enviada sem resposta da Sefin é anotada antes do envio e conferida depois. CFOP, CSOSN e o regime do prestador da NFS-e são
  conferidos antes do envio. **Quem usa o app Android com notas de todo mês precisa dizer nelas se o cliente retém o ISS.**
  Detalhes no CHANGELOG.
* **0.52.0: a NFC-e recusada depois de emitida sem internet tem conserto, e o app Android emite para ME/EPP e não
  optante.** A NFC-e se corrige com a mesma chave, no Caixa ou com o `numero` e a `serie` dela no pedido. A nota de
  homologação não gasta mais o número da produção: a pasta se separa sozinha na primeira gravação. A NF-e emitida pelo EPEC
  com a resposta perdida é transmitida pela retomada. No programa para Windows, a inscrição municipal deixou de ser
  obrigatória. **Quem usa o app Android como ME/EPP ou não optante precisa completar "Sua empresa".** Detalhes no CHANGELOG.
* **0.51.0: o Imposto Seletivo na NF-e e na NFC-e, e a alíquota do IBS e da CBS pela data da emissão.** O item do pedido
  em JSON ou da biblioteca ganha o campo `seletivo` (no programa para Windows, desde a 0.55.0): o cálculo e o grupo `IS` seguem as tabelas oficiais,
  em produção a partir de 02/02/2027, e a cobrança começa em 01/03/2027. O esquema XSD do leiaute novo ainda não foi publicado.
  A alíquota do IBS e da CBS passa a ser conferida pela data da emissão, e mais rejeições são ditas antes do envio. O
  DANFE e o cupom avisam quando os preços saem sem o IBS, a CBS e o IS. **Pedido que a SEFAZ recusaria pode dar erro
  aqui.** Detalhes no CHANGELOG.
* **0.50.0: a cobrança do IBS e da CBS começa em 01/03/2027.** É o que vale desde a decisão do STF de 21/12/2026 (ADIs
  8.053 e 8.071): janeiro e fevereiro de 2027 seguem as regras de 2026 (as alíquotas do destaque mudaram na 0.61.1). A SEFAZ confirmou a data
  em 24/12/2026 (NT 2025.002 v1.62) e falta o referendo do Plenário; se a data mudar, `[reforma] inicio_cobranca` na configuração resolve sem versão nova. O
  cupom da NFC-e sai com o preço que já inclui o IBS, a CBS e o IS quando a nota os soma no total. A conexão com o fisco
  passa ao OpenSSL 4. Detalhes no CHANGELOG.
* **0.49.0: a NF-e de entrada do usado leva o crédito presumido.** Quem compra bem móvel usado de pessoa física para
  revender (cClassTrib 410017) informa o crédito em `itens[].ibscbs.cred_pres`, no pedido em JSON ou na biblioteca (ainda
  sem tela), e declara ali o pagamento ao fornecedor, exigido em produção a partir de 26/04/2027. O que a SEFAZ recusaria
  no crédito presumido é dito antes de enviar. **Pedido com crédito em condição suspensiva (`cond_sus`) antes de 2027 na
  CBS, ou de 2033 no IBS, agora dá erro.** Detalhes no CHANGELOG.
* **0.48.5: certificado vencido não assina cancelamento, e campo em branco do IBS/CBS não vale zero.** Com o A1 vencido,
  o cancelamento, a carta de correção, a inutilização e os outros eventos são recusados na hora, com o motivo. Em
  `itens[].ibscbs` da NF-e, o texto vazio valia zero em alguns campos: agora vale como não informado ou é recusado com o
  nome do campo. **Pedido em JSON que passava assim pode mudar de valor ou dar erro.** Detalhes no CHANGELOG.
* **0.48.4: no app Android, uma nota por vez, e o formulário não se perde.** Não se sai mais da tela Emitir com o pedido
  no ar: voltar e emitir de novo podia gerar outra nota. Se o Android encerra o app em segundo plano, a tela e o que foi
  digitado voltam. Detalhes no CHANGELOG.
* **0.48.3: o IBS/CBS do item recusa o campo escrito em outra forma.** Em `itens[].ibscbs` da NF-e, a marca mandada como
  número, o grupo em outra forma ou o valor que faltava nele eram ignorados, e a conta seguia com outro valor. Agora a
  montagem recusa e diz o campo. **Pedido em JSON que passava assim agora dá erro.** Detalhes no CHANGELOG.
* **0.48.2: a NFS-e com o certificado vencido não sai, e os cadastros não perdem gravação.** A emissão com o A1
  vencido, ou que ainda não começou a valer, recusa antes de assinar e diz o que fazer. No aplicativo, duas gravações
  ao mesmo tempo no cadastro (a marca do mês feito numa nota mensal, por exemplo) não se desfazem mais. Detalhes no
  CHANGELOG.
* **0.48.1: a NFS-e devolvida incompleta pela Sefin fica pendente.** A nota que volta sem a chave, sem o número, sem a
  data de processamento ou com uma situação fora do leiaute não é mais dada como autorizada nem guardada: fica
  pendente, com a chave para consultar depois. Detalhes no CHANGELOG.
* **0.48.0: a venda paga no Stripe vira NFS-e.** O `rustnf serve` recebe o aviso de pagamento do Stripe, confere a
  assinatura e monta o pedido da NFS-e pelo Checkout (tomador pelo CPF/CNPJ, serviço pelo cadastro, valor pago); por
  padrão o pedido espera a confirmação de uma pessoa, e o que falta vira pendência. Os segredos ficam no cofre do
  sistema (`rustnf stripe` e Configurações, Stripe, no programa para Windows), e a aba Vendas do Stripe da tela Pedidos
  mostra as vendas que esperam. Ainda não conferida contra uma conta do Stripe: comece pelo modo `aguardar` e com a
  chave de teste. Veja "Venda paga no Stripe vira NFS-e" e o CHANGELOG.
Das versões de dezembro: a ajuda para preencher a NF-e, com a busca do NCM e da classificação do IBS/CBS (0.47.0), o início da cobrança do IBS/CBS na configuração e o aviso dos valores comerciais na NF-e (0.46.0), o DANFE na NT 2026.010 v1.10 e a carta de correção do emitente sem IE na SVRS (0.45.0), os eventos de entrega no programa para Windows e o Imposto Seletivo da NT 2026.013 (0.44.0), os eventos de entrega da NF-e na API HTTP e no MCP (0.43.0), os eventos de entrega da NF-e na biblioteca e na linha de comando (0.42.0), o pagamento antecipado no item da NF-e e o programa para Windows sobre o GPUI oficial (0.41.0), o número da DPS reservado no programa para Windows e a assinatura mais estrita (0.40.3), o município de UF inexistente recusado na hora (0.40.2), as emissões simultâneas sem "pasta bloqueada" à toa (0.40.1), a NFC-e autorizada com alerta e as datas no fuso do emitente (0.40.0), a consulta da DPS com os 42 números (0.39.2), consertos sobre a 0.39.0 (0.39.1), a chave de idempotência e a NF-e errada parada antes da SEFAZ (0.39.0), mais de um programa na mesma pasta, a entrada da NF-e conferida e os erros que não ficam calados (0.38.0), a data da perda no estorno de crédito da NF-e (0.37.0), vários documentos referenciados no item da NF-e e o indicador de perda (0.36.0), a CBS de 2027 embutida e a NF-e do bem de capital usado (0.35.0), os eventos do 2o lote da NT 2026.011 na biblioteca (0.34.0), a compra governamental de 2027 e 2028 pelo ente comprador (0.33.0), os eventos do 1o lote da NT 2026.011 na biblioteca (0.32.0), a inscrição estadual conferida pela UF na NF-e e na NFC-e (0.31.0), o app Android com as notas de todo mês e o lembrete (0.30.0), o app Android com a busca dos códigos, a nota corrigida e cancelada e o limite do MEI (0.29.0), as informações complementares do DANFSe Especial (0.28.1), o DANFSe v2.1 e o DANFSe Especial v1.0 da NT 008 v1.03 (0.28.0), a leitura da NF-e com todos os documentos referenciados do item (0.27.0), o app Android com a lista das notas, o PDF e a nota sem confirmação (0.26.0), o app Android com o nome Nota no Bolso e a lista de clientes e serviços (0.25.0), o app Android para a NFS-e, com o APK assinado na release (0.24.0), o certificado recusado na emissão da NFS-e como recusa (0.23.1), o cadastro de produtos da NF-e e da NFC-e, os totais do mês e as NFS-e recebidas a partir de uma data (0.23.0), a NT 2025.002 v1.61 e o intermediador na NF-e e na NFC-e (0.22.0), os dois facultativos do DANFC-e 6.1, os tributos por item e os preços anunciados (0.21.0), o DANFC-e no Manual do DANFE NFC-e e QR Code 6.1, com o bloco "TRIBUTOS MERAMENTE
INFORMATIVOS" e o "Valor a Pagar" pelo `vNFTot` (0.20.0), a NFS-e no leiaute 1.02 e cada nota no endpoint em que foi emitida (0.19.0 e 0.19.1), o restante da NT 2025.002 v1.60 na NF-e (0.18.0), o guia da emissão no programa para Windows, o aviso antes de enviar, `rustnf nfe explicar` e
`rustnf nfe conferir --previsao` (0.17.0), a NFS-e de produção no leiaute da NT 004 (0.17.1), as regras da NT 2025.002 v1.60 e o pacote de esquemas PL_010i (0.16.0 e 0.16.1), o emitente
sem inscrição estadual com autorização na SVRS (0.15.0 e 0.15.1), a data de previsão de entrega e o Simples Nacional
pela data do PL_010h (0.15.0) e o pacote do mês para o contador (0.13.0). Tudo em [CHANGELOG.md](CHANGELOG.md).

## Em dia com as regras novas

A data que decide é a da emissão da nota, no ambiente dela: a mesma nota pode seguir uma regra em homologação e
outra em produção. Para saber o que muda para uma nota sua: `rustnf nfe conferir pedido.json --previsao`.

| norma | o que muda | produção a partir de | no rustnf |
|---|---|---|---|
| NFS-e: NT 009, Releases 1 a 3 | leiaute novo da DPS, com o IBS e a CBS | 08/12/2026, só nos endpoints novos (1.02, `https://sefin.nfse.gov.br/v2`); os atuais seguem no leiaute da NT 004 até uma Nota Técnica marcar o fim deles, e a adequação sugerida vai até 01/01/2027 | na produção restrita, o leiaute `auto` usa o novo desde 24/11/2026, na versão 1.02 desde a 0.19.0; em produção, com `[sefin] leiaute = "nt009"` desde a 0.19.0 (o padrão segue no da NT 004) |
| NF-e: NT 2026.007 v1.12 | emitente sem inscrição estadual (só IBS/CBS), autorizado pela SVRS; o do Rio Grande do Sul, pela SEFAZ-RS. A nota da v1.12 separa o RS, mas as regras dela (C17-11, rejeição 166, e 1P10-40, rejeição 188) ainda dizem SVRS para todos. Em homologação, em 30/12/2026, a SVRS recusou a nota do RS (410) e a SEFAZ-RS a autorizou e cancelou. Se a SEFAZ-RS recusar pelo endereço (166, 188 ou 410), o rustnf tenta uma vez na SVRS; sem resposta, não troca. A nota já emitida se consulta e se cancela onde foi autorizada, mesmo que a empresa tenha tirado a inscrição depois | 16/11/2026 | desde a 0.15.0 (programa para Windows e SVRS na 0.15.1) |
| NF-e: NT 2026.005 v1.01 e NT 2026.008 v1.01 (pacote PL_010h) | campos do Simples Nacional na NF-e e valor líquido do produto | 14/12/2026 (homologação desde 26/10/2026) | pela data, desde a 0.15.0 |
| NF-e: NT 2026.002 v1.11 | regras I08-180, BA02-35 e VC02-40, adiadas | 14/12/2026 | pela data |
| NF-e: NT 2025.002 v1.60 (pacote PL_010i) | `competApur` na transferência de crédito, nota de débito 09, débitos 03 e 08 bloqueados (1289), pagamento e troco contra o `vNFTot` | 14/12/2026 (homologação desde 07/12/2026) | pela data, desde a 0.16.0 e a 0.16.1; exceções de alíquota da complementar, do crédito 01 e do débito 04, PIS e COFINS de 2027 e CBS monofásica pela nota referenciada desde a 0.18.0; bem de capital usado (`gRedBC`) e art. 408 (`indTransicao408`) desde a 0.35.0; até 99 documentos referenciados no item e o `indRefPerda` desde a 0.36.0; data da perda no estorno de crédito (`dPerda`) e as regras do estorno na nota de perda desde a 0.37.0; exceção 4 da UB56 (CRT 2 sem `tpRegimeIBSCBS`, pCBS zero) desde a 0.47.0 |
| NF-e e NFC-e: NT 2025.002, regra UB12-10 | item sem o grupo do IBS e da CBS recusado para a empresa do regime normal (1115) | homologação desde 01/07/2026; produção sem data | no programa para Windows, o grupo sai preenchido desde a 0.56.0; na linha de comando, na API e na biblioteca, vai no campo `ibscbs` do item |
| NF-e: NT 2025.002 v1.61 | devolução da CBS recusada também na NF-e (1187), `cCredPres` que só se apropria por evento recusado no item (1368), crédito presumido do emitente com inscrição na Suframa | 09/12/2026 (publicação, produção imediata) | desde a 0.22.0 |
| NF-e e NFC-e: NT 2025.002 v1.62 | adiamento da cobrança para 01/03/2027: até 28/02/2027 a SEFAZ aceita as alíquotas do IBS de 2026 e de 2027 (1026, 1036) e, na nota emitida desde 01/01/2027, as duas da CBS (0,9% e 10,4%; 1037); a compra governamental de União, estado, DF ou município sai da 1026 e da 1036; na monofasia de combustíveis, a CBS só por unidade (1246, 1258) | 24/12/2026 (publicação, efeito imediato); a CBS por unidade em 01/03/2027 (homologação 01/01/2027) | pela data, desde a 0.53.0 |
| NF-e e NFC-e: Comunicado Conjunto RFB/CGIBS de 23/12/2026 | o destaque do IBS e da CBS com as alíquotas reais (0,05% + 0,05% e 10,4%), ainda como teste até 28/02/2027; o Simples sem a opção pelo regime regular não destaca | 01/01/2027 | pela data, desde a 0.61.1 |
| NF-e: NT 2026.010 v1.10 | DANFE com o leiaute da Reforma Tributária; na v1.10, monofasia e IS Ad Rem no item e os valores comerciais com os tributos (total da nota pelo `vNFTot`) | 01/12/2026 (v1.10: até 01/2027) | pela data; a v1.10 desde a 0.45.0; o aviso dos valores comerciais no `infAdFisco` (item 4.13) desde a 0.46.0 |
| NFC-e: Manual do DANFE NFC-e e QR Code 6.1 | bloco "TRIBUTOS MERAMENTE INFORMATIVOS" (IBS, CBS e IS) e "Valor a Pagar" pelo `vNFTot`; preço anunciado com os tributos, obrigatório quando incidem; tributos de cada item, facultativos | publicação do Ato Técnico Conjunto 14 (03/12/2026) | desde a 0.20.0; os tributos por item desde a 0.21.0; preço com os tributos derivado do XML desde a 0.50.0 (quando a nota não deixa derivá-lo, saem os do XML com um aviso) |
| NF-e: NT 2026.011 v1.01, 1o lote | eventos 211122 (crédito de CBS na devolução de venda anterior a março de 2027, no Ambiente Nacional) e 211134 (aceite de crédito por nota de débito) | 18/01/2027 (homologação 11/01/2027) | pela data, na biblioteca, desde a 0.32.0 |
| NF-e: NT 2026.008 v1.01 | regra NB01-30 (ICMS previsto no pagamento antecipado) | 01/03/2027 (homologação 01/02/2027) | pela data |
| NF-e e NFC-e: NT 2026.013 v1.00 | Imposto Seletivo: grupo `IS` do item no leiaute novo, `ISTot` e as tabelas cClassTribIS e NCMIS (IT 2026.004) | campos em 02/02/2027 (homologação 25/01/2027) e regras em 15/03/2027 (homologação 25/01/2027); o imposto se cobra com o IBS e a CBS, desde 01/03/2027 | pela data, desde a 0.51.0; no programa para Windows e com a falta recusada (1013), desde a 0.55.0; o DANFE e o DANFC-e leem o grupo desde a 0.44.0. O esquema XSD do leiaute novo ainda não foi publicado: o grupo segue a tabela da NT e será conferido com ele quando sair |
| NF-e: NT 2023.002 v1.02 | autorização assíncrona recusada (cStat 129) | 05/04/2027 (homologação 01/02/2027) | pela data |
| NF-e: NT 2026.011 v1.01, 2o lote | dez eventos novos de apuração (estornos de crédito, área incentivada, pagamento antecipado, consórcio), campos novos no 112130, 211124 e 211110, estornos de bens e serviços também na NFC-e | 05/04/2027 (homologação 08/03/2027) | pela data, na biblioteca, desde a 0.34.0 |
| NF-e: NT 2025.002 v1.60, 3a onda | alíquota do IBS na compra governamental de 2027-2028 pelo ente comprador (UB18-20, 1313; UB37-20, 1314); declaração de pagamento ao fornecedor no crédito presumido 04 (UB122a-20, 1325) | 26/04/2027 (homologação 29/03/2027) | pela data, desde a 0.33.0; a declaração desde a 0.49.0 |
| NF-e: NT 2021.003 v1.50 | GTIN no Cadastro Centralizado, grupo V | 01/09/2027 (homologação 01/04/2027) | pela data |
| LC 214/2025: início da cobrança do IBS e da CBS | fim do período de testes de 2026: alíquotas da lei, PIS e COFINS dispensados, IBS, CBS e IS no `vNFTot` | 01/03/2027, pelo acordo nas ADIs 8.053 e 8.071, homologado pelo relator no STF em 21/12/2026 com eficácia imediata (falta o referendo do Plenário), e confirmado pela SEFAZ na NT 2025.002 v1.62; pela LC 214/2025 era 01/01/2027 | pela data, desde a 0.46.0; o padrão é 01/03/2027 desde a 0.50.0; o início troca, para o processo inteiro, por `reforma::calendario::definir_inicio_cobranca` na biblioteca ou por `[reforma] inicio_cobranca` no `rustnf.toml` (os meses antes dele seguem as regras de 2026, com as alíquotas de 2027 no destaque) |

As datas vêm do cronograma de cada Nota Técnica (Portal Nacional da NF-e e Portal da NFS-e) e estão em
`crates/rustnf/src/nfe/vigencias.rs`.

## O que emite

| | NFS-e | NF-e (modelo 55) | NFC-e (modelo 65) |
|---|---|---|---|
| montar, conferir as regras e assinar | sim | sim | sim, com o QR Code (versões 2 e 3) |
| emitir, consultar, cancelar | sim (Sefin Nacional) | sim (SEFAZ da UF, contingência SVC e EPEC) | sim (SEFAZ da UF, só em lote síncrono); contingência off-line (`tpEmis` 9) |
| outros eventos | análise fiscal e os eventos do contribuinte | carta de correção, eventos da apuração do IBS/CBS, inutilização | ainda não |
| documento auxiliar | DANFSe (PDF) | DANFE (PDF, A4 retrato) | DANFC-e (PDF de bobina de 80 e 58 mm e bytes ESC/POS, feature `danfce`); o DANFE Simplificado Tipo 2 da NF-e (`tpImp` 6) sai da assinatura com o QR Code, sem o PDF |
| notas recebidas de terceiros | baixa as notas e os cancelamentos em que a empresa figura (só lê) | distribuição de DF-e e manifestação do destinatário | não se aplica |
| linha de comando, API HTTP e MCP | sim | sim | sim |
| programa para Windows | sim | sim, em um assistente por passos (emitir com EPEC, produtos, nota anterior como modelo, configurar, ver, DANFE, conferir, cancelar, carta, inutilizar, retomar) | sim: o **Caixa** (venda rápida pelo teclado, cupom, contingência off-line, fechar o caixa) e a NFC-e na lista de Notas (cupom, conferir, cancelar, retomar) |

A NFC-e tem a biblioteca (features `nfe`, `nfe_sefaz` e `danfce`: leitura do modelo 65, montagem, QR Code, envio, contingência
off-line e o DANFC-e, `rustnf::danfce::{dados, pdf, escpos}`, veja `crates/rustnf/examples/danfce.rs`), a camada de aplicação,
a linha de comando (`rustnf nfce`), a API HTTP (`/nfce/`) e o MCP (`*_nfce`). O programa para Windows tem o **Caixa** (veja [Caixa (NFC-e)](#caixa-nfc-e)).

## Telas

| | |
|---|---|
| ![Início: emitente, ambiente, certificado e pedidos do assistente](docs/imagens/telas/01_inicio.png) | ![Nova nota de serviço com o cliente escolhido do cadastro](docs/imagens/telas/02_nova_nota.png) |
| **Início**: o que o rustnf vai usar e o que espera a sua confirmação | **Nova nota (NFS-e)**: cliente do cadastro, conferência enquanto você digita |
| ![Nova NF-e em cinco passos](docs/imagens/telas/03_nova_nfe.png) | ![Caixa da NFC-e com três produtos e pagamento por Pix](docs/imagens/telas/04_caixa.png) |
| **Nova NF-e**: venda de mercadoria em cinco passos, em palavras de balcão | **Caixa (NFC-e)**: busca do produto, pagamento e o cupom na hora |
| ![Notas de serviço com a linha de totais](docs/imagens/telas/05_notas.png) | ![Pacote do mês para o contador](docs/imagens/telas/06_pacote.png) |
| **Notas**: busca, filtros e os totais do que está na lista | **Pacote do mês**: um .zip com os XML, os eventos e a lista, para o contador |
| ![Clientes e serviços](docs/imagens/telas/07_clientes.png) | ![Pedidos do assistente de IA](docs/imagens/telas/08_pedidos.png) |
| **Clientes e serviços**: guardados uma vez, escolhidos na nota | **Pedidos do assistente**: nada é emitido até você confirmar |
| ![Caixa: a SEFAZ recusou a venda e o guia mostra o que houve, o que fazer, onde corrigir e a fonte](docs/imagens/telas/09_caixa_recusa_guia.png) | |
| **Guia da emissão**: quando a SEFAZ recusa, o que houve, o que fazer, onde corrigir e a fonte | |

As telas são do programa para Windows no modo de demonstração, com dados fictícios, nos temas claro e escuro.

## Emitir uma NFS-e: passo a passo

Para a NF-e, veja o [passo a passo da NF-e](#passo-a-passo). Pelo programa para Windows:

1. Baixe o `.zip` da versão mais recente em [Releases](https://github.com/Admnwk/rustnf/releases), descompacte e abra o
   `rustnf-gui.exe` (sobre o aviso do Windows no primeiro uso, veja [Baixar pronto](#baixar-pronto)).
2. No primeiro uso, preencha os três passos: os dados do **emitente**, o **certificado A1** (o arquivo `.pfx` e a senha,
   com o botão "Testar certificado") e a **pasta das notas**.
3. Confira, no canto superior direito, que o ambiente é **Produção restrita (testes)**. É o padrão; nele as notas não
   têm efeito fiscal.
4. Abra **Nova nota** e preencha o tomador, o serviço e os valores. O painel ao lado mostra o que falta; quando ele
   disser "Tudo certo", clique em **Emitir nota** e confirme.
5. A nota autorizada aparece em **Notas**: abra-a para ver os dados, gerar o DANFSe em PDF ou cancelar.
6. Quando os testes derem certo, troque o ambiente para **Produção** em Configurações. A partir daí cada nota tem valor
   fiscal, e a tela pede uma confirmação a mais antes de emitir.

Pela linha de comando (Windows ou Linux), com o pedido em JSON (modelo em `crates/rustnf-cli/exemplos/dps.json`):

```
$ export SENHA_A1='...'
$ rustnf dps conferir pedido.json
$ rustnf emitir pedido.json --pfx certificado.pfx --senha-env SENHA_A1 --ambiente restrita
```

Os detalhes de cada passo estão em [Programa para Windows](#programa-para-windows) e em
[Linha de comando](#linha-de-comando).

## Estado

<details>
<summary>O que foi conferido, parte por parte, e o que só o teste real prova</summary>

O rustnf segue a documentação oficial, e cada parte foi conferida contra ela:

* o XML é validado nos esquemas oficiais (XSD): 210 NF-e e NFC-e no pacote PL_010h v1.03, além dos eventos, da
  inutilização e da distribuição de DF-e;
* as regras vêm do MOC, das notas técnicas e do Anexo I da NFS-e, cada uma com o código de rejeição que a SEFAZ ou a
  Sefin Nacional daria;
* a prévia do IBS/CBS é conferida nos casos da calculadora oficial da Receita Federal;
* o QR Code da NFC-e é conferido por um cálculo independente; o DANFE, contra o Anexo II do MOC, e o DANFC-e, contra o
  Manual do DANFC-e;
* o envio, a resposta perdida, a duplicidade, a contingência e a retomada com a mesma chave (sem nota gêmea) foram
  percorridos com um transporte de teste e, na NF-e e na NFC-e, contra um servidor de teste local.

Em 29/11/2026 houve o primeiro teste com um certificado A1 de verdade (ICP-Brasil), só onde a nota não tem efeito
fiscal: na produção restrita da Sefin Nacional, uma NFS-e simples foi autorizada, cancelada (101101) e o evento foi
consultado; na homologação de uma SEFAZ, uma NF-e simples de venda interna foi autorizada, cancelada (110111) e
consultada; e o status do serviço respondeu na homologação de oito UF (entre elas SP, MT, PR e a SVAN, que pedem o
certificado por renegociação TLS 1.2). O resto continua sem prova real, parte por parte na tabela abaixo. É aí que você
ajuda, e sem risco: comece pela produção restrita (NFS-e) ou pela homologação (NF-e e NFC-e), onde a nota não tem
efeito fiscal. Conte como foi pelo modelo **"Relato de emissão"** (aba Issues). O relato de quem
conseguiu vale tanto quanto o de quem achou erro.

Parte por parte:

| parte | como foi conferida | o que só o teste real prova |
|---|---|---|
| XML da DPS e regras antes do envio | contratos em `crates/rustnf/tests/casos/`, comparados texto a texto; regras lidas no Anexo I oficial | provado para uma DPS simples, sem tomador, na produção restrita (29/11/2026); os outros casos (tomador, deduções, IBS/CBS, obra, imóvel) seguem sem prova |
| assinatura | conferida pelo próprio verificador e por um XML assinado fora da biblioteca | a Sefin Nacional validou a assinatura SHA-256 (o padrão) na produção restrita (29/11/2026); SHA-1 (`--assinatura sha1`) segue sem prova |
| cliente da Sefin Nacional | transporte de teste (resposta perdida, 5xx, E0014, consulta da nota, da DPS e de evento, cancelamento, pedido de análise fiscal, conferência da situação das notas em lote) | chamada real com TLS mútuo e certificado A1 na produção restrita (29/11/2026): emissão, cancelamento e consulta do evento; a consulta de DPS, o pedido de análise fiscal e a atualização da situação em lote não foram feitos contra a Sefin, e o que ela responde aos eventos de manifestação (202201 e seguintes) e às sequências de um mesmo tipo de evento não foi conferido |
| prévia do IBS/CBS | casos de teste da calculadora oficial da Receita Federal | comparar com os valores de uma NFS-e autorizada |
| montagem e assinatura da NF-e (feature `nfe`) | 188 XML de contrato validados no XSD oficial 4.00 (pacote PL_010h v1.03), regras com o código da rejeição, assinatura conferida pelo verificador da própria biblioteca | uma NF-e simples de venda interna foi autorizada na homologação de uma SEFAZ (29/11/2026); os outros grupos e regimes seguem sem prova |
| cliente da SEFAZ para a NF-e (feature `nfe_sefaz`) | transporte de teste (autorizada, denegada, rejeitada, lote em processamento, resposta perdida, duplicidade 204 e 539, Fault, HTTP de erro, corte do assíncrono), esquemas XSD oficiais para os pedidos e o `nfeProc` e um servidor de teste local (fora do repositório) | status, autorização, consulta e cancelamento feitos na homologação de uma SEFAZ real com certificado A1, e o status em oito UF (29/11/2026), com as raízes da ICP-Brasil e o TLS mútuo; os outros serviços e UF seguem sem prova, e o espaço de nomes e a ação SOAP não foram conferidos no WSDL publicado |
| eventos, inutilização e contingência SVC do cliente da SEFAZ (feature `nfe_sefaz`) | transporte de teste (cancelamento homologado, fora do prazo e recusado por prazo, carta de correção, EPEC, evento da apuração do IBS/CBS, evento sem resposta que a consulta acha, não acha ou também não responde, duplicidade 573, inutilização 102, 563 e 998, AC, BA e SP sem o serviço, SVC por UF), 68 validações nos esquemas XSD oficiais (`envEvento` de cada tipo, `inutNFe`, `procEventoNFe`, `ProcInutNFe`) e um servidor de teste local (fora do repositório) | só o cancelamento foi feito contra uma SEFAZ real (homologação, 29/11/2026); os WSDL de `NFeRecepcaoEvento4` e `NFeInutilizacao4` não foram lidos; o `cOrgao` 91 do EPEC e o `cOrgao` da UF nos eventos da apuração seguem o texto do MOC e da NT, sem confirmação de uma SEFAZ |
| distribuição de DF-e e manifestação do destinatário (feature `nfe_sefaz`) | transporte de teste (138 com resumo, NF-e completa, resumo de evento e evento; 137 e a espera de uma hora; 656 e o bloqueio; rejeição; serviço parado; `docZip` corrompido, acima do limite de descompressão e de esquema desconhecido; lacuna de NSU fechada por `consNSU`, e o 656 no meio dela; NSU repetido, recuado ou sem avanço; salto grande; laço `sincronizar` com `gravar` falhando; os quatro eventos 210200, 210210, 210220 e 210240, cada regra de justificativa e de combinação, certificado de outro CNPJ-base, resposta perdida com a consulta que acha, não acha ou também não responde, duplicidade 573), 42 validações nos esquemas XSD oficiais (pedido `distDFeInt`, `envEvento` de cada tipo e o `detEvento` pelo esquema do tipo, `procEventoNFe`, `retDistDFeInt`, `resNFe` e `resEvento`) e um servidor de teste local (fora do repositório) percorrendo a fila sem pular NSU, manifestando e provocando o 656 | nenhuma chamada ao Ambiente Nacional real e nenhum certificado A1 real; o WSDL de `NFeDistribuicaoDFe` não foi lido (a operação `nfeDistDFeInteresse` e o espaço de nomes vêm da NT 2014.002 e de uma biblioteca pública gerada do WSDL, não do próprio WSDL); o prazo da manifestação (rejeição 596) não é conferido; não se viu uma consulta real da NF-e devolver as manifestações (a recuperação depende disso); o procNFe lido da distribuição não foi validado no esquema completo da NF-e (só o pacote da distribuição e o dos eventos) |
| DANFSe | contrato de conteúdo e leiaute | comparar com um DANFSe emitido pelo portal |
| DANFE da NF-e (feature `danfe`) | contrato de conteúdo, plano das folhas e desenho; medidas, código de barras (decodificado de volta na chave) e corpos de fonte conferidos nas operações; fotos das folhas conferidas contra o Anexo II | nenhum DANFE conferido por fiscal ou SEFAZ e nenhum impresso em papel; a leitura do código de barras por um leitor óptico |
| DANFC-e (feature `danfce`) | 17 casos de conteúdo por divisão do Manual (consumidor identificado e não identificado, vários itens, pagamentos com troco, acréscimo e desconto, homologação, contingência off-line pendente nas duas vias, cancelada, resumido, 58 mm, tributos da reforma no total e em cada item, preço anunciado) e 12 recusas com o motivo; PDF com bytes estáveis, uma página, texto extraível e QR decodificado de volta no `qrCode` do XML (leitor independente); ESC/POS com bytes estáveis, colunas 48, 42 e 32, páginas de código e o comando do QR (nível M) com o texto exato | nenhuma impressão em impressora real, nenhum DANFC-e conferido por fiscal ou SEFAZ e nenhum QR lido por aplicativo de consulta de SEFAZ |
| NFC-e (modelo 65, features `nfe` e `nfe_sefaz`) | 8 XML de contrato (a NFC-e simples, com consumidor, off-line, de entrega e a NF-e com `tpImp` 6) e os 202 da NF-e, 210 ao todo, validados no esquema oficial 4.00 (pacote PL_010h v1.03); 38 regras do MOC e da NT 2026.002 com o código da rejeição; o QR Code (versões 2 e 3, on-line e off-line) com o hash SHA-1 e a assinatura RSA conferidos por um cálculo independente (Python, fora do repositório) e o `infNFeSupl` aceito pelo esquema; transporte de teste (autorização síncrona no endereço da NFC-e, consulta, cancelamento, status, lote assíncrono recusado, contingência off-line) e um servidor de teste local (fora do repositório), que aceitou a NFC-e on-line (QR versões 2 e 3), a off-line, a consulta e o cancelamento | nenhum envio a uma SEFAZ real, nenhum certificado A1 real e nenhum CSC real; nenhum QR Code lido por um aplicativo de consulta de SEFAZ; os endereços do QR Code e da consulta por chave vêm das páginas do Portal Nacional da NFC-e (AM, MA e a homologação de RR ficam fora da tabela), a da consulta por chave é de 2018; os endereços dos webservices da NFC-e e o mapa UF-autorizador não foram conferidos num WSDL nem numa chamada; o cancelamento por substituição (110112) e a inutilização da NFC-e não foram feitos |
| faces da NF-e (camada `rustnf-app`, `rustnf nfe`, API HTTP `/nfe/` e MCP) | transporte de teste (autorizada, denegada, rejeitada que não gasta número, número já autorizado com outra chave, resposta perdida com a nota pendente e retomada sem nota gêmea, reenvio da mesma NF-e, cancelamento, carta de correção numerada pela pasta, inutilização, EPEC e sua transmissão, status), pasta de notas e configuração; DANFE gerado da nota guardada; um servidor de teste local, fora do repositório, pela linha de comando, pela API (curl) e por um cliente MCP mínimo escrito para o teste; rotas e ferramentas por requisição em memória, com transporte de teste | nenhuma NF-e real foi emitida, consultada nem cancelada por estas faces, nenhum certificado A1 real foi usado e nenhuma SEFAZ real foi chamada (nem a de homologação); nenhum cliente MCP de terceiros leu as ferramentas |
| faces da NFC-e (camada `rustnf-app` e `rustnf nfce`: CSC no cofre, pasta `nfce/` de numeração própria, emissão, off-line, retomada, pendentes e fechamento do caixa, cancelamento com aviso de prazo, DANFC-e como arquivo) | transporte de teste (autorizada, rejeitada que não gasta número, denegada, resposta perdida com a nota pendente e retomada da mesma chave, off-line com o prazo, transmissão da off-line e a recusa dela anotada, decisão automática antes do envio, cancelamento, pendentes e `--fechar-caixa` com o código de saída, CSC que não vaza para JSON, `Debug` nem arquivo da pasta, numeração do 65 separada do 55 e pasta antiga do 55 lida igual), cofre em memória, DANFC-e gerado da pasta e do XML (PDF e ESC/POS com bytes estáveis) e um servidor de teste local, fora do repositório, pela linha de comando | nenhuma NFC-e real, nenhuma SEFAZ real (nem a de homologação), nenhum certificado A1 real, nenhum CSC real e nenhuma impressão em impressora real; o prazo de cancelamento de cada UF (só o nacional de 24 horas tem fonte), o cancelamento por substituição (110112) e a inutilização da NFC-e não foram feitos; o programa para Windows tem, para a NFC-e, a linha própria abaixo |
| API HTTP e MCP da NFC-e (`/nfce/` e as 7 ferramentas `*_nfce`, no mesmo servidor da NF-e) | rotas e ferramentas sobre o transporte de teste e uma pasta temporária: um teste por rota e ferramenta e desfecho (autorizada, rejeitada, sem resposta e retomada da mesma chave, off-line e transmissão, cancelamento com aviso de prazo, status, pendentes e fechamento do caixa), 404 sem `--permitir-emissao`, 401 sem o Bearer, `tools/list` com e sem o Bearer, campo desconhecido e CSC recusados sem envio, CSC que não aparece em resposta, no schema nem na pasta de notas, duas NFC-e e uma NFC-e com uma NF-e ao mesmo tempo, NFC-e sem configuração utilizável; e o servidor de verdade contra um servidor de teste local (fora do repositório), por `curl` e por um cliente MCP mínimo | nenhuma NFC-e real, nenhuma SEFAZ real, nenhum CSC real e nenhum cliente MCP de terceiros |
| faces dos documentos recebidos e da manifestação (`rustnf nfe recebidas`, `/nfe/recebidas/` e 4 ferramentas do MCP) | transporte de teste (vários lotes até o 137, queda no meio de um lote sem pular NSU, 656 gravado e a chamada seguinte que diz a hora sem ir à rede, documento que não abre e é relido, ciência, confirmação e as recusas antes da rede, baixa por chave com e sem ciência, pasta e configuração da 0.4.0; e a pasta falhando em cada chamada de disco da sincronização, da manifestação e da baixa) e um servidor de teste local (fora do repositório) pela linha de comando, pela API e por um cliente MCP mínimo | nenhuma chamada ao Ambiente Nacional real e nenhum certificado A1 real; o programa para Windows tem a linha própria abaixo |
| eventos de entrega da NF-e (Comprovante de Entrega 110130/110131 e Insucesso na Entrega 110192/110193: biblioteca, `rustnf-app`, `rustnf nfe entrega`, `/nfe/entrega/`, 3 ferramentas do MCP e o detalhe da NF-e no programa para Windows) | montagem campo a campo e cada regra do esquema e das datas (821 a 824); hash conferido contra o SHA-1 do Python; os seis `envEvento` assinados (com e sem os opcionais) validados nos esquemas oficiais de cada evento, e 13 defeitos postos à mão recusados por eles; transporte de teste (135, 136, 825, resposta perdida com a consulta que acha o evento, certificado de outro CNPJ recusado sem rede); pela pasta: a sequência, o segundo evento recusado (825) e a NF-e que não se cancela com entrega valendo (826); pelo servidor, sobre o transporte de teste: o fluxo das três rotas, as três ferramentas, a recusa sem rede (imagem que não é base64 ou vazia, data fora do formato, só uma coordenada, motivo fora da lista, campo a mais) e o token de preparar (pedido aguardando com o documento de quem recebeu mascarado e sem a imagem; a confirmação registra); no programa para Windows, pelos botões do detalhe sobre a SEFAZ de demonstração: comprovar, o botão que passa a cancelar o comprovante valendo, cancelar, a entrega não realizada com "outro motivo" pedindo a justificativa, a marcação de produção e o botão desligado dizendo o que falta | nenhuma chamada real ao Ambiente Nacional nem à SVRS; no programa para Windows, a escolha da imagem pelo diálogo de arquivo do Windows não roda no teste automático |
| programa para Windows, NF-e (`rustnf-gui`: assistente de emissão em cinco passos, cadastro de produtos, nota anterior como modelo, contingência EPEC, configurar, lista, detalhe, DANFE, conferir, cancelar, carta de correção, inutilizar e retomar) | testes do modelo (a tabela das escolhas fiscais com o CFOP conferido na tabela da biblioteca, o pedido que o assistente monta passando pela montagem da aplicação nos casos típicos do Simples e do regime normal, o que a pessoa editou à mão nunca sobrescrito, cadastro com arquivo ruim, rascunho, a nota anterior lida do XML, texto de cada erro e desfecho) e do programa no ambiente de teste do GPUI com respostas de teste, sem rede (transporte roteirizado, sem rede): o assistente do início ao fim (autorizada, com o produto novo entrando no cadastro), o produto do cadastro, a rejeitada que se corrige e sai com o mesmo número, a nota sem resposta que só o Retomar resolve (um único envio, nenhuma nota gêmea), a SEFAZ fora e o EPEC (que não é oferecido com nota sem resposta na pasta), a produção sem a marcação (nenhuma chamada), o clique duplo, a nota anterior como modelo e a tela de produtos; uso manual pelo exemplo de demonstração | nenhuma NF-e real, nenhuma SEFAZ real (nem a de homologação), nenhum EPEC real e nenhum certificado real pela interface; a venda ao exterior, o IPI, a venda por intermediador e o valor unitário com mais de duas casas não passam pelo assistente (vão pela linha de comando); o DANFE aberto no leitor de PDF de outra máquina; o lado Linux só pelo CI |
| NFS-e recebidas (`rustnf recebidas`, `/recebidas` e 3 ferramentas do MCP, sobre `nfse::adn`) | transporte de teste, de ponta a ponta: duas notas (empresa tomadora e empresa prestadora) e um cancelamento gravados no lugar certo, com o cursor só depois dos documentos; o mesmo lote duas vezes sem duplicar nada; queda na gravação que deixa o cursor no lote anterior; "nenhum documento" que grava a espera de uma hora e a chamada seguinte que não vai à rede; evento que chega antes da nota; cancelamento que chega à nota da pasta de emitidas e nunca desfaz um cancelamento; aviso de numeração com a DPS usada fora do programa (e sem aviso com número menor); cursor ilegível que é erro e não apaga nada; recusa, certificado recusado e sem resposta, cada um com o seu código de saída; lista com filtro por papel, situação, competência e texto; 401 sem o Bearer e 404 sem `--permitir-emissao`. A regra de cada documento foi lida nos manuais oficiais do ADN. Na produção restrita do ADN (29/11/2026), com certificado A1 real: a consulta sem `cnpjConsulta` é recusada (HTTP 400, `REJEICAO` sem código) e com o documento do próprio certificado é aceita (`TipoConsulta` `CnpjBase`); fila vazia respondida com HTTP 404 e E2220 a partir do NSU 0, e E2230 na consulta pontual | a leitura de notas e eventos reais (a fila do certificado usado estava vazia), o endereço de produção (o manual só traz o da produção restrita), o tamanho do lote, a espera de uma hora aplicada ao contribuinte (vem do manual dos municípios), a continuidade do NSU e se o cancelamento vem como evento na fila do titular |
| programa para Windows, NFC-e (`rustnf-gui`: o Caixa pelo teclado com cupom, desconto, CPF opcional e pagamento com troco, o cupom como arquivo, a contingência off-line, "Fechar o caixa", a seção NFC-e das Configurações com o CSC no cofre, e a NFC-e na lista de Notas com detalhe, conferir, cancelar e retomar) | testes do modelo (o pedido do cupom passando pelo `montar_pedido` estrito da aplicação com o contexto da NFC-e: dinheiro com troco, Pix, cartão, duas formas, desconto rateado, com e sem CPF, Simples e regime normal; troco e totais; o CSC fora de texto de tela e de `Debug`; o texto de cada desfecho; o prazo da off-line e o aviso de fechamento vindos da aplicação) e do programa no ambiente de teste do GPUI com respostas de teste, sem rede: a venda do início ao fim pelo teclado até o cupom em PDF e ESC/POS, a rejeitada que sai com o mesmo número, a sem resposta que só o Retomar resolve (um único envio), a SEFAZ fora antes de enviar (off-line, Fechar o caixa e Transmitir com a MESMA chave), a produção sem a marcação (nenhuma chamada), o CSC sem cofre e o CSC guardado no cofre sem tocar o arquivo nem a nota, o rascunho que sobrevive, o cancelamento com o aviso do prazo e o Retomar da off-line pela lista; uso manual pelo exemplo de demonstração | nenhuma NFC-e real, nenhuma SEFAZ real (nem a de homologação), nenhum certificado real e nenhum CSC real pela interface; a impressão em impressora real (o programa só gera o arquivo do cupom); a inutilização e a carta de correção (a NFC-e não tem carta, e a aplicação não inutiliza o modelo 65) e a via do estabelecimento da off-line não estão no programa; o cupom aberto no leitor de PDF de outra máquina; o lado Linux só pelo CI |
| programa para Windows, NF-e recebidas (`rustnf-gui`: a opção Recebidas (compras) em Notas, buscar notas novas com a última busca e a espera, o detalhe do resumo e da nota completa, baixar com a ciência, o DANFE e as quatro respostas à nota) | testes do modelo (a lista com situação da nota e resposta da empresa separadas, busca e filtro, 2 mil registros; o texto de cada resultado de buscar, baixar e responder; as regras do diálogo conferidas contra a função da biblioteca em todas as combinações) e do programa no ambiente de teste do GPUI com um Ambiente Nacional de teste: buscar traz as notas novas, a espera desliga o botão com o horário e clicar não chama nada, o resumo baixado com a ciência vira a nota completa com DANFE, cada uma das quatro respostas, o que a aplicação recusa antes de enviar, a produção sem a marcação (nenhuma chamada), a recusa do Ambiente Nacional e a resposta sem retorno; uso manual pelo exemplo de demonstração | nenhuma chamada real ao Ambiente Nacional (nem a de homologação) e nenhum certificado real pela interface; o prazo da resposta (o programa não o calcula e nenhuma fonte dele foi usada); a busca de documentos que o Ambiente Nacional guarda há mais de 90 dias; o lado Linux só pelo CI |
| programa para Windows, NFS-e recebidas (`rustnf-gui`: a opção Serviços (recebidas) em Notas, com a lista por papel e situação, buscar notas novas com a última busca e a espera, o aviso da numeração com o botão que ajusta, o detalhe e o DANFSe) | testes do modelo (a linha e o filtro por papel a partir das notas da pasta, a busca por nome, documento, número e chave, o texto de cada resultado da busca: notas novas, nada novo, espera com o horário, certificado recusado, recusa do ADN, sem resposta, e o aviso da numeração) e do programa no ambiente de teste do GPUI com um ADN de teste (o cliente real da biblioteca sobre um transporte de teste): buscar traz as notas novas, a espera desliga o botão com o horário e clicar não chama nada, o aviso da numeração aparece com o botão que ajusta, o filtro por papel, o detalhe, o DANFSe com a marca de cancelada, a janela estreita; uso manual pelo exemplo de demonstração | nenhuma consulta real ao ADN pela interface (nem a de homologação) e nenhum certificado real; notas com intermediário e a leitura de notas reais (a fila do certificado usado estava vazia); o lado Linux só pelo CI |
| programa para Windows (`rustnf-gui`) | testes do modelo (máscaras, conferência, pedido, prévia, sugestão, rascunho, lista das notas, detalhe, cancelamento, conferência em lote, histórico de eventos, pedido de análise fiscal, confirmação e recusa de nota recebida, consulta pela chave e pela DPS e prévia avulsa), dos fluxos com emissor de demonstração e pasta temporária e do programa no ambiente de teste do GPUI; uso manual do programa em modo de depuração e pelo exemplo de demonstração | emitir, consultar ou cancelar uma nota real pelo programa: nenhuma nota real foi emitida, consultada nem cancelada por esta interface, e nenhuma consulta de DPS ou de evento, nenhuma conferência de situação e nenhum evento (análise fiscal, confirmação, recusa) foi feito por ela contra a Sefin; só o emissor de demonstração respondeu; o DANFSe aberto no leitor de PDF de outra máquina; uma chamada real à Sefin pelo botão "Testar conexão"; exame do programa em outras escalas de tela; o executável de release aberto numa máquina sem as ferramentas de desenvolvimento |

Na NFS-e, se a assinatura for recusada, repita com `--assinatura sha1` e diga no relato qual das duas passou.
Correção é bem-vinda por pedido de mudança, com a fonte oficial citada e um caso no contrato (veja `CONTRIBUTING.md`).

</details>

## O que faz

| comando | o que faz |
|---|---|
| `rustnf dps montar` | lê o JSON de um pedido e escreve o XML da DPS (não assinado) |
| `rustnf dps conferir` | confere as regras do Anexo I e diz "ok" ou a recusa (campo e motivo) |
| `rustnf dps esquema` | imprime o JSON Schema do pedido da DPS |
| `rustnf calcular` | prévia da base de cálculo e do IBS/CBS (Reforma Tributária, LC 214/2025), como a calculadora da Receita Federal |
| `rustnf danfse` | gera o DANFSe em PDF (NT 008) a partir do XML da NFS-e autorizada, ou de uma nota da pasta de notas (`--chave`) |
| `rustnf emitir` | monta, assina com o certificado A1 e envia a DPS à Sefin Nacional (idempotente) |
| `rustnf consultar` | consulta uma NFS-e pela chave de acesso, ou a chave que uma DPS gerou (`--dps <id>` ou `--numero`) |
| `rustnf cancelar` | cancela uma NFS-e (evento 101101) |
| `rustnf evento consultar` | consulta um evento da NFS-e (chave, tipo e sequência) |
| `rustnf evento registrar` | registra um evento que o contribuinte pede, como o pedido de análise fiscal (101103) |
| `rustnf evento tipos` | lista os tipos de evento que o contribuinte registra, com a descrição e o autor |
| `rustnf serve` | sobe a API HTTP e o servidor MCP |
| `rustnf config mostrar` / `caminho` | a configuração efetiva e de onde veio; o arquivo em uso |
| `rustnf senha guardar` / `apagar` | guarda a senha do certificado no cofre do sistema (Windows) |
| `rustnf notas listar` | lista as notas guardadas na pasta de notas, com filtro por período, situação e texto; em texto, JSON ou CSV |
| `rustnf notas exportar` | copia para uma pasta os XML das notas de um mês e a lista delas em CSV, ou (`--zip`) grava o pacote do mês em um `.zip` com os três modelos (o que vai para a contabilidade) |
| `rustnf notas reindexar` | refaz o índice da pasta de notas a partir dos XML guardados |
| `rustnf notas atualizar` | confere na Sefin a situação das notas da pasta (cancelada, substituída, em análise fiscal) e atualiza o índice |
| `rustnf notas numero` | mostra a próxima DPS da série; com `--proximo`, continua a numeração de quem já emitia por outro sistema |
| `rustnf clientes listar` / `mostrar` / `gravar` / `apagar` / `importar` / `exportar` | o cadastro de clientes, para pedir a nota só pelo apelido: veja [Cadastros de clientes, de serviços e de produtos](#cadastros-de-clientes-de-serviços-e-de-produtos) |
| `rustnf servicos listar` / `mostrar` / `gravar` / `apagar` / `importar` / `exportar` | o cadastro de serviços, para pedir a NFS-e só pelo código do serviço |
| `rustnf produtos listar` / `mostrar` / `gravar` / `apagar` / `importar` / `exportar` | o cadastro de produtos, para pedir cada item da NF-e e da NFC-e só pelo código do produto |
| `rustnf recebidas sincronizar` / `listar` / `mostrar` / `cursor` / `danfse` | as NFS-e recebidas pelo ADN (a empresa como prestadora, tomadora ou intermediária) e o cancelamento delas; só lê: veja [NFS-e recebidas](#nfs-e-recebidas) |
| `rustnf nfe montar` / `conferir` / `emitir` / `consultar` / `cancelar` / `corrigir` / `inutilizar` / `status` / `epec` / `pendentes` / `danfe` / `notas` | a NF-e (modelo 55): veja [NF-e](#nf-e-modelo-55) |
| `rustnf certificado mostrar` | mostra o titular, o documento, a validade e os avisos do certificado A1 |
| `rustnf sefin testar` | testa a conexão com a Sefin Nacional e a aceitação do certificado |

Nenhuma regra fiscal mora no binário: ele lê a entrada, chama a biblioteca (`crates/rustnf`) e escreve a saída. A
biblioteca monta a DPS no leiaute que o ambiente recebe no dia (`"leiaute": "auto"`, o padrão: o da NT 009 com os
Releases 1 a 3 na produção restrita, leiaute 1.02 desde 08/12/2026; em produção, o 1.01, que os endpoints em uso seguem recebendo; com
`"producao"` ou `"nt009"` o leiaute fica fixo), confere as regras antes do envio,
lê o retorno, calcula a prévia do IBS/CBS, gera o DANFSe e fala com a Sefin Nacional por mTLS com o A1 em memória.
Valores e percentuais usam inteiros de ponto fixo, nunca ponto flutuante. A DPS não leva IBS/CBS calculado (quem
calcula é a Sefin Nacional): `calcular` é só uma prévia; vale o que voltar na NFS-e.

A biblioteca tem também, atrás da feature `nfe`, a base da NF-e (modelo 55): a chave de acesso de 44 posições
(montar, conferir, decompor e achar em texto), o calendário das Notas Técnicas, a leitura do XML autorizado para uma
struct e a tabela de códigos de retorno (`cStat`) do MOC. Monta e assina o XML da NF-e 4.00 a partir de um pedido em JSON
(`rustnf::nfe::montagem`, formato em [docs/NFE_PEDIDO.md](docs/NFE_PEDIDO.md)), com as regras do MOC e das Notas Técnicas
conferidas antes e o IBS/CBS de mercadoria (inclusive o Simples Nacional da NT 2026.005). A montagem cobre também
o combustível (grupo `comb`), o medicamento e a rastreabilidade do item, a cobrança (`cobr`), o transporte completo
(transportadora, veículo, reboques, vagão, balsa, volumes e lacres), a exportação e a compra, e devolve avisos (PIS e
COFINS que não combinam com o regime informado; Simples sem regime regular e `gIBSCBS`) junto do XML. Com a feature `nfe_sefaz`, **a
biblioteca ENVIA a NF-e assinada**: `rustnf::nfe::sefaz` traz os endereços oficiais dos webservices por UF e ambiente,
o SOAP 1.2 com certificado A1, o status do serviço, a autorização (síncrona, e assíncrona até a data de corte da NT
2023.002 v1.02), o retorno do recibo e a consulta pela chave. Se a resposta se perde, o cliente consulta a chave antes de
qualquer reenvio e nunca produz nota com outra chave; o resultado diz em palavras se a nota foi autorizada, denegada,
rejeitada ou ficou sem resposta (veja `crates/rustnf/examples/nfe_sefaz.rs`). O mesmo cliente **registra eventos**:
cancelamento (o prazo é o da legislação da UF: fora dele a SEFAZ recusa com 501 ou homologa com 155, e o resultado diz
qual), carta de correção (a carta nova substitui as anteriores), EPEC no Ambiente Nacional e os eventos da apuração do
IBS/CBS da NT 2025.002, todos assinados com o A1; guarda o `procEventoNFe` pelo texto cru; e, se a resposta do evento
se perde, consulta a nota antes de qualquer reenvio (nunca cria um segundo cancelamento nem uma carta de sequência
nova por causa disso). **Inutiliza numeração** (`inutNFe`), e nas UF que acabaram com o serviço (AC, BA e SP desde
11/11/2026, NT 2023.002 v1.02) devolve o erro em palavras sem chamar a rede (`nfe::sefaz::inutilizacao::disponivel`
diz se a UF ainda tem o serviço). **Envia à contingência SVC**: a nota com `tpEmis` 6 ou 7 vai ao endereço da SVC-AN ou
da SVC-RS da UF (Ato COTEPE/ICMS 39/12), e a consulta e o cancelamento dela também (a SVC não registra carta de
correção nem inutiliza: MOC 7.00, Anexo III). Com a feature `danfe`, **gera o DANFE em PDF**
(`rustnf::danfe::pdf`, A4 retrato, várias folhas, MOC 7.00 Anexo II e o leiaute da NT 2026.010; veja
`crates/rustnf/examples/danfe.rs`). A NF-e tem a camada de aplicação (`rustnf-app`), a linha de comando (`rustnf nfe`, veja [NF-e](#nf-e-modelo-55)), a API HTTP (`/nfe/`) e o MCP, e o
programa para Windows (veja [Nova NF-e](#nova-nf-e-assistente-de-venda)); o modelo 65 (NFC-e) tem o seu caminho. A leitura não
confere a assinatura XML.

Com a mesma feature, a biblioteca **baixa os documentos de que um CNPJ ou CPF é interessado** (`rustnf::nfe::sefaz::dfe`, `NFeDistribuicaoDFe` do Ambiente Nacional) e **registra a manifestação do destinatário** (210200 confirmação, 210210 ciência, 210220 desconhecimento e 210240 operação não realizada, `ClienteSefaz::manifestar`). A distribuição devolve cada documento aberto (gzip com limite de tamanho) e lido: resumo da NF-e (`resNFe`), NF-e completa (lida pelo mesmo leitor da NF-e), resumo de evento e evento; o que não é reconhecido ou não abre volta cru, nunca é descartado. O `Cursor` guarda o último NSU, a espera de uma hora (depois do 137, do `ultNSU` igual ao `maxNSU` e do 656) e as lacunas: a biblioteca decide o próximo NSU e quando esperar, nunca pula nem repete um NSU e fecha a lacuna por `consNSU`; a aplicação só persiste o cursor, a cada lote, junto dos documentos (veja `crates/rustnf/examples/nfe_dfe.rs`). A aplicação, a linha de comando (`rustnf nfe recebidas`), a API HTTP e o MCP também as têm: veja [Documentos recebidos](#documentos-recebidos).

## O que o rustnf não é

O rustnf é a parte **fiscal**: monta, confere, assina, envia, consulta, cancela e guarda as notas, e explica a recusa. Os
cadastros (clientes, serviços e produtos) existem só para preencher a nota: guardam o que vai para o XML e nada além.

Não entram, nem como cadastro nem como tela:

* estoque, saldo ou movimentação de mercadoria;
* custo, margem, tabela de preços ou promoção (o `valor_unitario` e o `valor` do cadastro são só o padrão que preenche a
  nota quando o pedido não traz);
* fornecedor, categoria, grupo, foto ou variação de produto;
* contas a pagar e a receber, boleto, financeiro, comissão;
* cálculo de imposto que dependa da regra de cada empresa (a base e o valor do ICMS, do PIS e da COFINS vêm no pedido; o
  programa confere as contas que o MOC manda conferir, mas não decide a base).

Quem precisa disso usa um sistema de gestão e chama o rustnf pela [API HTTP](#api-http) ou pelo [MCP](#mcp) com o pedido
completo: o rustnf continua sendo o emissor por trás dele.

## Instalação

### Baixar pronto

Cada versão publicada traz, na página de Releases, um `.zip` para Windows (64 bits) com `rustnf.exe` (linha de comando)
e `rustnf-gui.exe` (programa para Windows), um `.tar.gz` com a linha de comando para Linux e, desde a 0.24.0, um
`.apk` para celular Android (8 ou mais novo, `arm64-v8a`; instale permitindo a origem, como em [App
Android](docs/ANDROID.md)). Não há instalador:
descompacte e execute. As versões anteriores continuam na mesma página, para quem preferir. No Windows (10 ou 11)
não é preciso instalar mais nada: a biblioteca C vai dentro do executável. Para emitir você precisa do seu certificado
A1 (`.pfx`) e da senha dele.

O executável **não tem assinatura de código**. No primeiro uso o Windows pode mostrar "O Windows protegeu o
computador" (SmartScreen): clique em "Mais informações" e depois em "Executar assim mesmo". Antes, confira o
SHA-256 do arquivo baixado com o `SHA256SUMS.txt` da mesma release (no PowerShell:
`Get-FileHash arquivo.zip -Algorithm SHA256`).

### Compilar

Precisa do Rust estável 1.92 ou mais novo: é a versão mínima que as dependências declaram. O projeto é compilado e
testado com a versão estável atual. Precisa também de Perl e de um compilador C (no Windows, o do Visual Studio Build
Tools): o cliente HTTPS com o certificado usa o OpenSSL, compilado junto com o projeto na primeira vez (alguns minutos),
para que o executável não dependa de nada instalado. No Linux o Perl já vem no sistema; no Windows, o Strawberry Perl
serve.

```
git clone https://github.com/Admnwk/rustnf
cd rustnf
cargo build --release -p rustnf-cli
```

O executável fica em `target/release/rustnf` (`rustnf.exe` no Windows). O programa para Windows é outro executável
(veja [Programa para Windows](#programa-para-windows)). A biblioteca e a camada de aplicação
(`crates/rustnf-app`: operações, configuração, cofre e pasta de notas, sem tela nem servidor) são compartilhadas pelo
binário e por qualquer interface que use o mesmo arquivo de configuração. Não é preciso nenhum programa externo: o
DANFSe em PDF é escrito pelo próprio binário, com as fontes embutidas.

## Linha de comando

Convenções: dado no stdout, diagnóstico no stderr; `--json` onde a saída padrão é texto; onde se espera um arquivo,
`-` lê do stdin. Códigos de saída:

| código | significado |
|---|---|
| 0 | ok |
| 1 | falha interna |
| 2 | erro de uso ou de entrada (opção errada, JSON inválido, arquivo ausente, certificado que não abre) |
| 3 | recusa de regra (a DPS não passa no Anexo I, a prévia não pode calcular, a Sefin rejeitou) |
| 4 | erro de rede ou resposta de erro da Sefin Nacional |

Os exemplos abaixo usam os arquivos de `crates/rustnf-cli/exemplos/` (só documentos fictícios).

Para completar comandos e opções com Tab, gere o script do seu shell (powershell, bash, zsh, fish ou elvish):

```sh
rustnf completar powershell | Out-String | Invoke-Expression   # PowerShell; ponha no $PROFILE para valer sempre
source <(rustnf completar bash)                                 # bash
```

Para gerar o cliente da API HTTP na sua linguagem, use a descrição dela em OpenAPI 3.1. O comando não precisa de servidor no ar:

```sh
rustnf openapi > rustnf-openapi.json
```

### Montar e conferir a DPS

```
$ rustnf dps montar crates/rustnf-cli/exemplos/dps.json
<?xml version="1.0" encoding="UTF-8"?><DPS xmlns="http://www.sped.fazenda.gov.br/nfse" versao="1.01"><infDPS Id="DPS3550308..."> ...

$ rustnf dps conferir crates/rustnf-cli/exemplos/dps.json
ok

$ rustnf dps conferir pedido-com-erro.json --json     # saida 3
{"campo": "infDPS/prest/regTrib/regApTribSN", "codigo": "recusa", "mensagem": "...", "ok": false}
```

O JSON do pedido tem a forma de `rustnf::nfse::Dps` (veja `crates/rustnf/tests/casos/nfse_nacional.json` para dezenas
de casos). Valores aceitam número ou texto. `rustnf dps esquema` imprime o JSON Schema do pedido, com a descrição de
cada campo (`--emissao` para o do `emitir`, que não exige o que a configuração completa).

**Campo de nome errado.** Um campo que a DPS não conhece (erro de digitação, campo no grupo errado) não entra no XML.
O `emitir` o **recusa** (código 3) antes de abrir o certificado e de qualquer envio: uma nota sem o desconto que se
quis dar tem valor fiscal. Para emitir mesmo assim, ignorando o campo, use `--ignorar-desconhecidos`. `dps montar` e
`dps conferir` só avisam no stderr, com o caminho (`valores.desconto_incondicional`), e a saída `--json` traz a lista em
`campos_desconhecidos`; com `--estrito`, eles também recusam:

```
$ rustnf dps conferir pedido.json
ok
aviso: campo desconhecido no pedido, ignorado: valores.desconto_incondicional (confira o nome)

$ rustnf dps conferir pedido.json --estrito          # saida 3
erro: valores.desconto_incondicional: campo desconhecido no pedido: confira o nome
```

### Prévia do IBS/CBS

```
$ rustnf calcular crates/rustnf-cli/exemplos/calculo.json
{
  "bases": { "regime_regular": "80.00", "simples": null, "avisos": [], "erros": [] },
  "recusado": false,
  "tributos": { "base": "80.00", "ibs": "0.08", "cbs": { "aliquota": "0.90", "devido": "0.72", ... }, ... }
}
```

O JSON tem `{"base": {...}}` e/ou `{"tributos": {...}}`. Se vierem os dois e `tributos.base` faltar, vale a base do
regime regular calculada. Se a base registrar recusas de regra (`bases.erros`), a conta sai mesmo assim, `recusado` é
`true` e o código de saída é 3.

### DANFSe

```
$ rustnf danfse crates/rustnf-cli/exemplos/nfse.xml -o danfse.pdf
DANFSe gravado: 116902 bytes
$ rustnf danfse nfse.xml -o danfse.pdf --situacao cancelada --sem-canhoto
```

`--situacao` aceita `valida` (padrão), `cancelada` e `substituida` (marca d'água da NT 008). `-o -` escreve o PDF no
stdout.

Com a [pasta de notas](#pasta-de-notas) configurada, basta a chave de acesso (colada com ou sem espaços):

```
$ rustnf danfse --chave <chave>
<pasta>/2026/10/<chave>.pdf
$ rustnf danfse --chave <chave> -o danfse.pdf
```

O PDF sai do XML guardado, com a marca de cancelada quando a nota está cancelada na pasta. Sem `-o`, ele fica ao lado
do XML e o caminho dele sai no stdout.

### Emitir, consultar e cancelar

Precisam do certificado A1 (`.pfx`/`.p12`), do ambiente e da senha. **A senha nunca vem por argumento** (apareceria na
lista de processos e no histórico do shell): só por variável de ambiente (`--senha-env`) ou pela primeira linha do
stdin (`--senha-stdin`).

```
$ export SENHA_A1='...'
$ rustnf emitir pedido.json --pfx certificado.pfx --senha-env SENHA_A1 --ambiente restrita
autorizada
chave: <50 posicoes>
numero: 77

$ printf '%s\n' "$SENHA_A1" | rustnf consultar --chave <chave> --pfx certificado.pfx --senha-stdin --ambiente restrita --json

$ rustnf cancelar --chave <chave> --motivo 1 --justificativa "Valor digitado errado na nota" \
    --pfx certificado.pfx --senha-env SENHA_A1 --ambiente restrita
```

* `--ambiente producao|restrita` prevalece sobre o `ambiente` do pedido. Sem arquivo de configuração ele é obrigatório;
  com arquivo (ou `RUSTNF_AMBIENTE`), vale o `[sefin].ambiente`. `--pfx` segue a mesma regra.
* Sem `--senha-env` nem `--senha-stdin`, a senha vem do cofre do sistema, se houver uma guardada (veja
  [Configuração](#configuração)).
* Sem `emissao` (`dhEmi`) no pedido, vale "agora menos 60 s" (`--folga-relogio`), para o relógio local adiantado não
  cair na regra E0008.
* A emissão é idempotente: resposta perdida, erro 5xx ou E0014 fazem a biblioteca consultar a DPS antes de reenviar o
  MESMO XML. Nunca renumere a DPS (`numero`) para "tentar de novo".
* A DPS e os eventos são assinados com RSA e SHA-256. `--assinatura sha1` (ou `RUSTNF_ASSINATURA`, ou
  `[sefin].assinatura`) troca para SHA-1; o leiaute não fixa o algoritmo.
* Motivos de cancelamento: `1` erro na emissão, `2` serviço não prestado, `9` outros; a justificativa é obrigatória.
* `--json` imprime o resultado completo (inclui a NFS-e lida e os alertas); sem ele, um resumo.
* O pedido com campo desconhecido é recusado antes de abrir o certificado; `--ignorar-desconhecidos` emite mesmo
  assim, sem o campo (veja [Montar e conferir a DPS](#montar-e-conferir-a-dps)).

## Configuração

Um arquivo TOML único, lido pela linha de comando e por qualquer outra interface. Exemplo comentado, só com dados
fictícios: [`crates/rustnf-cli/exemplos/rustnf.toml`](crates/rustnf-cli/exemplos/rustnf.toml).

**Onde ele mora.** `--config <arquivo>` (arquivo inexistente é erro); sem a opção, a variável de ambiente
`RUSTNF_CONFIG` (inexistente também é erro); sem ela, o local padrão: no Windows `%APPDATA%\rustnf\rustnf.toml`, nos
outros sistemas `$XDG_CONFIG_HOME/rustnf/rustnf.toml` ou `$HOME/.config/rustnf/rustnf.toml`. Se nem o local padrão
existir, valem os padrões e nada muda em relação a usar só opções. `rustnf config caminho` mostra o que vale e
`rustnf config mostrar [--json]` mostra a configuração efetiva e de onde veio.

**Precedência**, em todo parâmetro: opção da chamada > variável de ambiente `RUSTNF_*` > arquivo > padrão. As
variáveis: `RUSTNF_AMBIENTE`, `RUSTNF_PFX`, `RUSTNF_ASSINATURA`, `RUSTNF_TEMPO_LIMITE_SEFIN`, `RUSTNF_FOLGA_RELOGIO`,
`RUSTNF_SERIE`, `RUSTNF_NOTAS_PASTA`, `RUSTNF_CANHOTO`, `RUSTNF_ENDERECO`, `RUSTNF_PORTA`, `RUSTNF_LIMITE_CORPO`,
`RUSTNF_TEMPO_LIMITE` e `RUSTNF_ORIGENS_PERMITIDAS` (separadas por vírgula); para a NF-e, `RUSTNF_NFE_AMBIENTE`, `RUSTNF_NFE_SERIE`, `RUSTNF_NFE_CONTINGENCIA` e `RUSTNF_NFE_TEMPO_LIMITE`; para a Reforma, `RUSTNF_INICIO_COBRANCA`. Campo desconhecido no arquivo é recusado,
e os valores são conferidos (ambiente, código do município, CNPJ/CPF, números, anos de alíquota repetidos...) com a
seção e o campo no erro.

| seção | campos |
|---|---|
| `[emitente]` | `cnpj` ou `cpf`, `nome`, `inscricao_municipal`, `municipio` (IBGE, 7 dígitos), `op_simples` (1, 2 ou 3), `regime_apuracao` (0 = não informar), `regime_especial`, `serie`, `aliquota_iss` (vazio = não informar) |
| `[sefin]` | `ambiente` (`producao` ou `restrita`), `pfx`, `assinatura` (`sha256` ou `sha1`), `tempo_limite_s`, `folga_relogio_s`, `leiaute` (`auto` ou `nt009`: leiaute da NFS-e em produção), `ca_pem` (arquivo PEM com uma raiz de confiança a mais, para um servidor de teste seu) |
| `[sefin.urls]` | endereços que trocam os oficiais da NFS-e, para quem tem um servidor de teste seu (o rustnf não traz um): `sefin` (a base da Sefin Nacional) e `adn` (a do Ambiente de Dados Nacional, das notas recebidas); `https`, ou `http` só no próprio computador. Vale só no ambiente de teste: em produção, o rustnf recusa endereço que não é `.gov.br`, e a janela mostra o selo "Endereço não oficial" |
| `[notas]` | `pasta` (vazio = não guardar) |
| `[danfse]` | `canhoto` |
| `[nfe]`, `[nfe.endereco]`, `[nfe.urls]` | a NF-e: `ambiente`, `uf`, `ie`, `crt`, `regime_pis_cofins`, `ibscbs_regular_desde`, `serie`, `contingencia`, `motivo_contingencia`, `fantasia`, `tempo_limite_s`, `tentativas_retorno`, `intervalo_retorno_s`, `canhoto`, `ca_pem`, o endereço da empresa e os endereços que trocam os oficiais; veja [NF-e](#nf-e-modelo-55) |
| `[servidor]` | `endereco`, `porta`, `limite_corpo`, `tempo_limite_s`, `origens_permitidas` |
| `[interface]` | `tema` (`sistema`, `claro` ou `escuro`; padrão `sistema`): preferência do programa para Windows, a linha de comando não a usa |
| `[reforma]` | `inicio_cobranca` (`AAAA-MM-DD`, dia 1º de um mês de 2027; vazio = 01/03/2027, o do acordo homologado no STF em 21/12/2026) |
| `[[aliquotas]]` | `ano`, `cbs_referencia`, `cbs`, `ibs_uf`, `ibs_mun`, `fonte` (uma tabela por ano) |

* **`[emitente]`** completa o pedido da DPS no `emitir` (linha de comando, API HTTP e MCP), só nos campos que o pedido
  não traz (nunca sobrescreve): `prestador.documento`, `nome`, `im`, `op_simples`, `apuracao_sn`, `regime_especial`,
  `cmun_emissor` e `serie`. A `aliquota_iss` (ex. `2.00`) completa `valores.municipal.aliquota` só onde a DPS leva a
  alíquota: ISS tributável, sem regime especial, fora do MEI e, para ME/EPP, com o ISS retido. Configure-a só se o seu
  município não for conveniado ao sistema nacional (ou se for ME/EPP com ISS retido): em município conveniado a Sefin
  usa a alíquota do município e recusa a informada. Na interface, a Nova nota mostra o ISS estimado no resumo. A
  `inscricao_municipal` é opcional: informe-a só se a prefeitura a registrou no cadastro nacional da NFS-e (a Sefin recusa a
  nota com ela onde não há registro, E0120, e sem ela onde há, E0116).
* **`[[aliquotas]]`** valem no `calcular` (linha de comando, API HTTP e MCP) quando o JSON não traz `publicadas`: sem
  elas, a prévia de 2027 em diante usa o que a biblioteca assume; com elas, usa o número publicado. A CBS de 2027 já
  vem na biblioteca: referência de 10,5% (CBS de 10,4%) da Resolução do Senado Federal n. 61/2026; o redutor da compra
  governamental de 2027 (39,7%, art. 2o) está em `reforma::aliquotas::redutor_compra_gov`.
* **`[reforma] inicio_cobranca`** troca o início da cobrança do IBS/CBS (o fim do período de testes de 2026) em tudo
  que o programa monta e calcula: linha de comando, API HTTP, MCP e o programa para Windows (que o aplica ao abrir e ao
  salvar a configuração). Os meses de 2027 antes dele seguem as regras de 2026 (PIS/COFINS
  exigidos, IBS/CBS fora do `vNFTot`), mas o destaque já leva as alíquotas de 2027; até 28/02/2027 as de 2026 informadas no pedido também são aceitas. Sem a seção vale 01/03/2027, o do acordo nas ADIs 8.053 e 8.071, homologado
  pelo relator no STF em 21/12/2026 com eficácia imediata. Falta o referendo do Plenário: se ele não confirmar o acordo,
  `inicio_cobranca = "2027-01-01"` volta ao da LC 214/2025. Valor que não serve é recusado com o campo, também no programa para Windows,
  que não abre a configuração até ele ser corrigido. O app Android não depende dele: emite só a NFS-e.
* **`[servidor]`** é o que `rustnf serve` usa quando a opção não é dada.
* **`[interface]`** guarda só o tema do programa para Windows; `sistema` segue o tema do Windows.
* **Sem segredo no arquivo.** Não existe campo de senha nem de token; `senha` ou `token` no arquivo é recusado como
  campo desconhecido.

### Cofre da senha do certificado

A senha do certificado vem de `--senha-env`, de `--senha-stdin` ou, na falta das duas, do **cofre do sistema**. No
Windows é o Gerenciador de Credenciais (serviço `rustnf`; o item é identificado pelo CNPJ do `[emitente]` ou, sem
ele, pelo nome do arquivo `.pfx`). Nos outros sistemas o cofre não é usado: continue com variável de ambiente ou stdin.
`RUSTNF_COFRE=desligado` desliga o cofre.

```
$ rustnf senha guardar --config rustnf.toml --senha-env SENHA_A1     # confere que a senha abre o .pfx e grava
$ rustnf emitir pedido.json --config rustnf.toml                    # sem --senha-env: usa o cofre
$ rustnf senha apagar --config rustnf.toml
```

A senha continua **impossível** de passar por argumento.

### Conferir o certificado e a conexão

```
$ rustnf certificado mostrar --config rustnf.toml
Certificado OK: OFICINA TESTE (11.***.***/****-81), valido ate 20/11/2027.
titular: OFICINA TESTE
documento: 11222333000181
emissor: AC EXEMPLO (ICP-Brasil)
validade: de 2026-11-20 a 2027-11-20 (364 dias)

$ rustnf sefin testar --config rustnf.toml
Conexao com o SEFIN ok, certificado aceito.
ambiente: restrita
```

* **`certificado mostrar`** abre o `.pfx` e não usa a rede. Os avisos (vence em 30 dias ou menos, não é da
  ICP-Brasil, é de outro CNPJ que o do `[emitente]`) saem no stderr. O CPF do titular aparece mascarado. Sai com
  código 3 quando o certificado não assina hoje (vencido ou ainda não válido), o que serve para um aviso agendado:
  com `--json`, o campo `dias_restantes` diz quanto falta.
* **`sefin testar`** faz **uma chamada real** à Sefin Nacional do ambiente configurado: a consulta de uma chave que
  não existe. A resposta "não encontrada" prova que a conexão e o certificado foram aceitos; nada é emitido nem
  alterado. Sai com código 3 se o certificado não assina hoje (nesse caso nada vai para a rede) e com 4 se a Sefin
  não respondeu ou recusou o certificado.

As duas aceitam `--pfx`, `--senha-env`, `--senha-stdin` e `--json`, com as mesmas regras de
[Emitir, consultar e cancelar](#emitir-consultar-e-cancelar).

### Rede com proxy ou firewall

A conexão com a Sefin Nacional e com as SEFAZ leva o certificado do cliente (TLS mútuo) e usa o OpenSSL que vem dentro
do executável: não depende de nada instalado. A chave do certificado fica só na memória do programa.

* **Firewall:** basta a saída TCP 443 para os endereços da Sefin e das SEFAZ (a tabela da NF-e está em
  `crates/rustnf/dados/nfe_ws.json`).
* **Proxy:** `HTTPS_PROXY` (ou `ALL_PROXY`) com `http://host:porta`, ou `http://usuario:senha@host:porta` quando o proxy
  pede autenticação (Basic; caractere especial na senha vai em `%XX`). `NO_PROXY` lista o que vai direto, separado por
  vírgula (`*` = tudo; `exemplo.gov.br` vale também para os subdomínios). O TLS vai por dentro do túnel `CONNECT`, de
  ponta a ponta. Proxy que só aceita NTLM ou Kerberos não é atendido: peça a liberação dos endereços fiscais.
* **Proxy ou antivírus que abre o HTTPS** (inspeção SSL, "verificar conexões seguras"): derruba o certificado do cliente,
  em qualquer emissor. Ponha os endereços da Sefin e das SEFAZ na exceção. A mensagem de erro lembra disso quando a
  falha é de TLS.
* A Sefin Nacional e algumas SEFAZ só pedem o certificado depois do pedido, por renegociação TLS 1.2; o cliente faz isso
  sozinho. TLS 1.3 é usado quando o servidor aceitar.

### Consultar a DPS, eventos e a situação das notas

Mesmas opções de certificado, senha e ambiente de `emitir`, `consultar` e `cancelar`; `--json` onde há saída em texto.
Estes comandos foram conferidos com transporte de teste; a chamada à Sefin Nacional real é o que o teste real prova
(veja [Estado](#estado)).

```
# a chave que uma DPS gerou: pelo Id (45 posicoes) ou pela serie e o numero (o Id sai do [emitente] da configuracao)
$ rustnf consultar --dps <id da DPS> --pfx certificado.pfx --senha-env SENHA_A1 --ambiente restrita
$ rustnf consultar --serie 1 --numero 42 --com-nota --pfx certificado.pfx --senha-env SENHA_A1 --ambiente restrita

# um evento da nota (a sequencia padrao e' 1) e os tipos que o contribuinte registra
$ rustnf evento tipos
$ rustnf evento consultar --chave <chave> --tipo 101103 [--sequencia 2] --pfx certificado.pfx --senha-env SENHA_A1 --ambiente restrita

# pedido de analise fiscal para cancelamento (101103); com [notas].pasta, a nota passa a "em analise fiscal"
$ rustnf evento registrar --chave <chave> --tipo 101103 --motivo 1 --justificativa "Valor digitado errado na nota" \
    --pfx certificado.pfx --senha-env SENHA_A1 --ambiente restrita

# confere na Sefin a situacao das notas da pasta, de uma em uma
$ rustnf notas atualizar --de 2026-10-01 --ate 2026-10-31 --pfx certificado.pfx --senha-env SENHA_A1 --ambiente restrita
```

* `consultar --dps` e `--numero` devolvem a chave da NFS-e que a DPS gerou; com `--com-nota`, a nota também. DPS sem
  NFS-e sai com 4 (não encontrada).
* `evento consultar` só dá sucesso quando o evento devolvido é o da chave e do tipo pedidos; o evento que não existe
  sai com 4.
* `evento registrar` recusa (saída 3), antes de abrir o certificado, o cancelamento (101101, que tem o comando
  `cancelar` e marca a pasta de notas) e os eventos que o fisco ou o próprio sistema registram (105102, 105104,
  105105, 305101...). `evento tipos` mostra o que sobra, com a descrição e o autor. O autor do evento é o titular do
  certificado. Quando a resposta do pedido se perde, a biblioteca procura o evento pelo `dhEvento` do pedido em todas
  as sequências do tipo, e não aceita um evento antigo no lugar.
* `notas atualizar [--de --ate --situacao --busca] [--intervalo-ms N]` consulta uma nota e uma consulta por vez, com
  um intervalo entre elas (200 ms por padrão, cortesia com o serviço). A regra, parando no primeiro evento que decide:
  101101, 105104 ou 305101, cancelada; 105102, substituída; 101103 sem decisão (mais pedidos do que 105105), em análise fiscal;
  senão, autorizada, e a Sefin precisa confirmar que a nota existe. Imprime o que mudou e o que falhou e sai com 4 se
  alguma nota não pôde ser conferida (sem resposta, recusa, nota não encontrada). Uma nota que a pasta dá como
  cancelada ou substituída e que a Sefin não mostra assim **nunca volta para autorizada**: ela vai para as falhas, como
  divergência, e o índice não muda.

### Pasta de notas

Com `[notas].pasta`, o `emitir` guarda cada nota autorizada, sem banco de dados:

```
<pasta>/<AAAA>/<MM>/<chave>.xml   o XML da NFS-e autorizada que a Sefin devolve
<pasta>/indice.json               chave, numero, serie, data, valor, situacao, documento e nome do tomador
<pasta>/estado.json               o ultimo numero de DPS usado em cada serie
<pasta>/<AAAA>/<MM>/<chave>.pdf   o DANFSe, quando ja foi gerado para a nota (nao entra no indice)
```

Sem `numero` no pedido, o `emitir` usa o próximo da série. O número só avança em nota autorizada ou recuperada
(rejeitada ou pendente não gasta número) e nunca volta atrás. Nota recuperada é a que já existia na Sefin com
aquela série e aquele número de DPS: se os dados dela não forem os do pedido (sobra de uma tentativa anterior), a
resposta traz `recuperada_difere` com o que difere (tomador, valor, código do serviço, competência, ou a situação, quando a nota
que existe está cancelada ou substituída) e a nota do pedido
NÃO foi emitida: a `frase` diz isso, a linha de comando sai com código diferente de zero, a API responde 409 (com o JSON da
nota que existe e o envelope `erro`) e o MCP marca `isError`. Emita de novo, que o número já avançou. A nota recuperada traz também `cancelada` (`true`, `false`, ou `null` com um
`aviso`, quando a Sefin não respondeu). A situação de cada nota no índice é `autorizada`, `cancelada`, `substituida` ou `analise_fiscal` (um índice com as duas últimas não é lido pela versão 0.4.0). O `cancelar` marca a nota como cancelada no índice; o `evento registrar` de um 101103 a marca em análise fiscal; o `notas atualizar` confere todas na Sefin; se a Sefin
recusar o pedido e a nota já tiver o cancelamento registrado (envio anterior sem resposta, ou feito em outro lugar), a
resposta é `registrado` com `recuperada: true`, e as mensagens da recusa vêm em `alertas`.
As gravações são atômicas (arquivo temporário e `rename`); o nome do arquivo vem só da chave de acesso conferida. A
emissão e o cancelamento pela API HTTP e pelo MCP usam a mesma pasta, do mesmo jeito.

```
$ rustnf notas listar                                       # todas, da mais recente para a mais antiga
$ rustnf notas listar --de 2026-10-01 --ate 2026-10-31      # um periodo (os dois dias inclusive)
$ rustnf notas listar --situacao cancelada --busca "padaria"
$ rustnf notas listar --csv > notas.csv                     # para planilha
$ rustnf notas exportar --mes 2026-10 --para contador/2026-10
$ rustnf notas exportar --mes 2026-11 --zip notas-2026-11.zip   # o pacote do mês: NFS-e, NF-e e NFC-e
$ rustnf notas totais --mes 2026-11                        # os totais do mês por modelo, sem gravar nada
$ rustnf notas reindexar
$ rustnf notas numero --proximo 1501                       # ja emitia por outro sistema: a ultima DPS foi a 1500
```

* **`listar`** filtra por período (`--de`, `--ate`), por situação (`--situacao autorizada|cancelada`) e por texto
  (`--busca`: nome do tomador sem acento, CPF/CNPJ dele, número da NFS-e ou da DPS, ou uma chave de acesso colada); os
  filtros valem juntos. `--json` e `--csv` trocam a saída. O CSV usa `;` como separador, vírgula decimal no valor e uma
  linha de títulos; texto que uma planilha leria como fórmula ganha um apóstrofo na frente.
* **`exportar`** copia para a pasta de destino (`--para`) o XML de cada nota de serviço do mês (`<chave>.xml`) e a lista delas
  (`notas.csv`), ou grava com `--zip` o **pacote do mês**: UM arquivo `.zip` com as pastas `nfse/`, `nfe/` e `nfce/` (só as
  que têm nota no mês), o XML autorizado de cada nota (na NF-e e na NFC-e, o `nfeProc` com o protocolo), os XML dos eventos
  que a pasta guarda (cancelamento, carta de correção, EPEC; na NFS-e, o evento do cancelamento, `<chave>-101101-1.xml`)
  e a `notas.csv` de cada modelo. A nota cancelada entra com o evento e a situação na lista; a NFS-e cancelada sem o
  evento guardado vai só na lista, sem o XML (`rustnf notas atualizar` busca o evento na Sefin). Nota de homologação
  fica fora quando o modelo está configurado em produção; com o modelo em teste, entra com aviso. O que ficou fora vai
  explicado no `LEIA-ME.txt` do pacote. Nota sem o XML na pasta consta da lista, sem o arquivo, e o comando avisa. Mês sem nota não cria arquivo. A gravação é atômica (o `.zip` aparece inteiro ou
  não aparece). A saída diz quantas notas de cada modelo entraram, **qual data valeu** e termina com os totais (`12 notas · R$ 3.959,40
  autorizadas · 1 cancelada (R$ 120,00)`; a cancelada nunca soma na autorizada). `--por competencia|emissao` escolhe a data da
  NFS-e: o contador fecha o mês pela **competência** do serviço (lida do XML guardado), então o padrão é `competencia` com
  `--zip` e `emissao` com `--para` (como sempre foi); **notas de serviço pela competência; NF-e e NFC-e pela data de
  emissão**. A nota de serviço sem XML na pasta cai pela emissão e o comando diz quantas. São cópias: nada sai da pasta de
  notas. O CSV leva o CPF/CNPJ do tomador inteiro (é o que a contabilidade precisa): trate o arquivo como dado pessoal.
* **`totais`** mostra os totais do mês sem gravar nada: uma linha por modelo que teve nota (notas de serviço, NF-e, NFC-e)
  e o total, com a mesma frase do pacote (`2 notas · R$ 150,50 autorizadas · 1 cancelada (R$ 120,00)`). As notas e a data
  são as do pacote do mês: a de serviço pela competência (`--por emissao` troca), a NF-e e a NFC-e pela emissão, a de
  homologação fora quando o modelo está em produção, com os mesmos avisos. `--json` dá `nfse`, `nfe`, `nfce` e `total`
  (contagens e valores como `"150.50"`), `data_do_mes` e `avisos`.
* **`reindexar`** refaz o `indice.json` a partir dos XML guardados, para quando o índice se perde ou fica ilegível. O
  índice que havia fica copiado como `indice.anterior.json`. O XML não diz se a nota foi cancelada: a marca de
  cancelada é aproveitada do índice anterior quando ele ainda é legível, e a NFS-e com o evento de cancelamento guardado
  volta como cancelada mesmo sem ele; o resto volta como autorizada e o comando avisa. A numeração da DPS não muda.
* **`numero`** mostra a próxima DPS da série (a do `[emitente]`, ou `--serie`). Quem já emitia por outro sistema passa
  `--proximo` com o número seguinte ao da última DPS de lá: a série continua dali. A numeração só anda para a frente,
  porque um número já usado faria a Sefin devolver a nota antiga em vez de autorizar a nova. Na interface:
  Configurações > Notas e DANFSe > "Continuar deste número".

### Cadastros de clientes, de serviços e de produtos

Para pedir a nota em poucas palavras ("emita a nota de serviço do cliente padaria, serviço revisão"; "venda 2 cafés para a
padaria"), o `rustnf` guarda três cadastros dentro da pasta de notas, ao lado das notas:

```
<pasta>/cadastros/clientes.json   {"versao": 1, "clientes": [ ... ]}
<pasta>/cadastros/servicos.json   {"versao": 1, "servicos": [ ... ]}
<pasta>/cadastros/produtos.json   {"versao": 1, "produtos": [ ... ]}
```

Sem `[notas].pasta` os cadastros não existem, e o pedido por referência volta recusado com "configure a pasta de notas para
usar cadastros". As gravações são atômicas e protegidas pela mesma trava da pasta de notas; um arquivo que não é o JSON
esperado é erro e nunca é reescrito por cima.

**Cliente** (quem recebe a nota: o tomador da NFS-e, o destinatário da NF-e, o consumidor da NFC-e). Os campos vazios
ficam fora do arquivo:

```json
{
  "apelido": "padaria",
  "documento": "11222333000181",
  "nome": "Padaria Exemplo LTDA",
  "inscricao_municipal": "4455",
  "inscricao_estadual": "ISENTO",
  "endereco": {"logradouro": "Rua das Flores", "numero": "10", "bairro": "Centro", "cmun": "3550308", "cep": "01001000", "municipio": "Sao Paulo"},
  "email": "contato@exemplo.com.br",
  "telefone": "1133334444"
}
```

O `apelido` é o nome curto que quem cadastra escolhe: único, sem diferença de maiúsculas e de acentos. O `documento` (CPF
ou CNPJ) é conferido pelo dígito verificador. O endereço usa os mesmos campos do tomador da DPS (`cmun`, `cep`, ...); para a
NF-e, o nome do município (`municipio`) e a `uf` (que, faltando, vem do código do município). `inscricao_estadual` (de 2 a 14
dígitos ou `ISENTO`) e `indicador_ie` (1, 2 ou 9; sem ele, a NF-e deduz da inscrição) servem à NF-e. O cliente do exterior
não tem documento: leva `nif` ou `sem_nif` (só na NFS-e).

**Serviço** (só NFS-e: a mercadoria da NF-e e da NFC-e não entra aqui):

```json
{
  "codigo": "revisao",
  "descricao": "Revisão periódica",
  "ctribnac": "140101",
  "cnbs": "123456789",
  "ctribmun": "0401",
  "aliquota": "2.5",
  "ibscbs": {"cind_op": "100301", "cst": "000", "cclass_trib": "000001"},
  "valor": "150.00"
}
```

`descricao` vai para a descrição do serviço da DPS; `ctribnac` é o código de tributação nacional; `aliquota` (do ISSQN, até
5) só entra onde o regime do emitente a leva na nota; `ibscbs` usa os mesmos nomes de campo do pedido; `valor` é o padrão,
usado quando o pedido não traz o valor.

**Produto** (a mercadoria da NF-e e da NFC-e), com os mesmos nomes de campo do item do pedido
([docs/NFE_PEDIDO.md](docs/NFE_PEDIDO.md)):

```json
{
  "codigo": "1001",
  "descricao": "Café torrado 500g",
  "ncm": "09012100",
  "cfop": "5102",
  "unidade": "UN",
  "valor_unitario": "15.90",
  "gtin": "7891000100103",
  "icms": {"codigo": "102", "orig": 0},
  "pis": {"cst": "49"},
  "cofins": {"cst": "49"},
  "ibscbs": {"cst": "000", "cclass_trib": "000001"}
}
```

`codigo` vai para o `cProd` da nota; `ncm` tem 8 dígitos (`00` para o que não é mercadoria); o `gtin` é conferido pelo dígito
verificador e pelo prefixo GS1 (as rejeições 611 e 882), e sem ele vale `SEM GTIN`; `cest`, `cbenef` e `extipi` também podem
entrar. `icms` guarda o CST (regime normal) ou o CSOSN (Simples), a origem e, se quiser, a alíquota (`p_icms`); `pis` e
`cofins`, o CST e a alíquota. **Nenhum valor de imposto é guardado nem calculado**: a base e o valor do ICMS, do PIS e da
COFINS dependem do item (desconto, frete, outras despesas) e vão no pedido, como sempre. Um grupo (`icms`, `pis`, `cofins`)
que o item traz é do item inteiro: o cadastro não mistura o seu grupo com o do pedido. O `ibscbs` do cadastro só completa o
CST e o `cClassTrib` do grupo `ibscbs` que o item já traz (com a base, `vbc`, que é do item). O `seletivo` guarda a
classificação do Imposto Seletivo (`cclass_trib_is`: `410003` para quem revende o produto já tributado, `000001` na primeira
venda de quem fabrica ou importa), o teor alcoólico (`p_alcool`), a alíquota do veículo (`p_is`), os litros de álcool do ano
anterior (`litros_alcool`) e a classificação sem a suspensão (`cclass_trib_is_reg`); ele só completa o grupo `seletivo` que o
item já traz sem a classificação, e a base é do item. O CFOP do cadastro vale como
está: na venda para outra UF, informe o CFOP no item (a conferência recusa o CFOP que não casa com o destino). O `icms` pode
guardar só a origem (`{"orig": 1}`, sem o CST): ela completa o grupo `icms` que o item traz sem `orig` e nunca cria o grupo.
`producao_propria` (`true` ou `false`; no CSV, `sim` ou `nao`) diz se o produto é fabricado pelo emitente ou comprado para
revender: só o programa para Windows o usa, para escolher o CFOP pelo destino quando o cadastro não fixa o `cfop`.

**O pedido por referência.** Nos pedidos de emissão da NFS-e (`rustnf emitir`, `POST /emitir`, `emitir_nfse`) e em
`dps conferir`, `dps montar`, `POST /dps/conferir`, `POST /dps/montar`, `conferir_dps` e `montar_dps`, o pedido aceita `cliente`
e `servico` no topo; na NF-e e na NFC-e, `cliente` no topo e `produto` em cada item:

```json
{
  "cliente": "padaria",
  "servico": "revisao",
  "valores": {"total": {"percentual_sn": "4.50"}}
}
```

```json
{
  "cliente": "padaria",
  "itens": [{"produto": "1001", "quantidade": "2"}, {"produto": "acucar", "quantidade": "1", "valor_unitario": "5.20"}],
  "pagamentos": [{"t_pag": "01", "valor": "37.00"}]
}
```

O cadastro preenche só o que o pedido NÃO traz (como o `[emitente]`): o que veio no pedido vale. Para mudar um campo do
serviço só neste pedido, `servico` pode ser um objeto com o `codigo`: `{"codigo": "revisao", "descricao": "Revisão de 10 mil
km"}`. Um `tomador` (ou `dest`) junto de `cliente` é recusado ("use cliente ou tomador, nao os dois"): o cadastro não se
mistura com os dados de outra pessoa. Campo de nome errado continua recusado. O resultado da emissão devolve o que foi usado,
com o documento mascarado: `"cliente": {"apelido", "nome", "documento"}`, `"servico": {"codigo", "descricao"}` e, na NF-e e na
NFC-e, `"produtos": [{"item", "codigo", "descricao"}]` (um por item completado; `item` é o número do item na nota). A recusa de
um produto diz o item: `itens[2].produto: ...`. O que só
confere ou monta a DPS (que não envia nada) completa também com o `[emitente]` e com o próximo número da série, sem reservá-lo.

**O programa nunca adivinha.** A referência se resolve, nesta ordem, pelo apelido (ou código) exato, pelo documento (só
dígitos) e pelo nome (ou descrição) que contém o texto. O primeiro passo que acha UM cadastro o usa. Se não acha nenhum, o
pedido é recusado ("cliente 'Y' nao cadastrado"); se acha mais de um, é recusado listando os candidatos (apelido, nome e
documento mascarado) e pedindo o apelido exato. Nenhum pedido é emitido com um cliente "parecido".

```
$ rustnf clientes gravar --arquivo padaria.json
$ rustnf clientes listar --busca pao
$ rustnf clientes importar clientes.csv                 # CSV (`;` ou `,`, UTF-8 com ou sem BOM) ou JSON; tudo ou nada
$ rustnf clientes importar clientes.csv --substituir    # o apelido que ja existe troca as colunas que a planilha tem
$ rustnf clientes exportar --csv --saida clientes.csv   # o que se exporta se importa de volta igual
$ rustnf servicos gravar --arquivo revisao.json
$ rustnf produtos importar produtos.csv                 # codigo;descricao;ncm;unidade;valor_unitario;icms.codigo;pis.cst;...
$ rustnf nfe emitir venda.json                          # {"cliente": "padaria", "itens": [{"produto": "1001", ...}], ...}
$ rustnf emitir pedido.json                             # {"cliente": "padaria", "servico": "revisao", ...}
```

A planilha de importação tem uma linha de títulos com os nomes dos campos (`apelido;documento;nome;...`; os do endereço
como `endereco.cmun`; os do produto como `icms.codigo`, `icms.orig`, `pis.cst`, `cofins.aliquota`). Se uma linha for recusada, **nada é gravado** e o comando diz cada linha recusada e o motivo.
Saídas: 0 ok; 2 entrada recusada (inclusive cliente que não existe ou referência ambígua). A lista (`listar`) mostra o
CPF/CNPJ mascarado; só `mostrar` e `exportar` trazem o cadastro inteiro.

Pela API HTTP e pelo MCP os cadastros só existem com `--permitir-emissao` e exigem o Bearer **também para ler** (têm CPF e
endereço de pessoas); o pedido de `conferir`/`montar` que usa o cadastro exige o Bearer igualmente.

**Pelo programa para Windows.** A tela "Clientes e serviços" cuida dos **mesmos** cadastros: duas abas (clientes e serviços), busca (a mesma da API), formulário com a conferência do próprio cadastro ao lado de cada campo, apagar com confirmação, importar (CSV ou JSON, com a conferência antes e tudo ou nada) e exportar. O programa para Windows, o servidor e o `rustnf mcp` escrevem no mesmo arquivo, sob a trava da pasta de notas. Veja "Clientes e serviços" em [Programa para Windows](#programa-para-windows). Os produtos ficam na tela **Produtos** do programa para Windows (a mesma que a Nova NF-e e o Caixa usam), que lê e grava este mesmo cadastro; importar e exportar produtos, por enquanto, só pela linha de comando, pela API ou pelo MCP.

### NFS-e recebidas

Além das notas que a empresa emite, o Ambiente de Dados Nacional (ADN) guarda as NFS-e em que ela aparece como **prestadora**
(emitidas por outro sistema, ou por este), como **tomadora** (os serviços que contratou) ou como **intermediária**, e os
eventos delas, como o cancelamento. `rustnf recebidas` baixa isso para a pasta de notas, com o mesmo certificado A1: só o
titular do certificado é consultado (sem procuração, sem outra raiz de CNPJ). **Só lê**: nenhum evento é registrado no ADN e
nada é emitido.

```
$ rustnf recebidas sincronizar                  # baixa o que ha de novo (o certificado e o ambiente, como na emissao)
$ rustnf recebidas sincronizar --desde 2026-12-01   # a primeira vez: comeca nesse dia, sem baixar o historico de antes
$ rustnf recebidas listar                       # da mais recente para a mais antiga
$ rustnf recebidas listar --papel tomador --situacao cancelada --de 2026-08 --ate 2026-10 --busca padaria
$ rustnf recebidas listar --csv > recebidas.csv
$ rustnf recebidas mostrar <chave>              # quem emitiu, valor, situacao, eventos e onde esta o XML
$ rustnf recebidas cursor                       # ate onde a fila foi baixada e quando se pode consultar de novo
$ rustnf recebidas danfse <chave> -o nota.pdf   # o DANFSe do XML guardado
```

* **Começar numa data.** Na primeira sincronização, `--desde AAAA-MM-DD` pergunta ao ADN o primeiro NSU gerado para você
  nesse dia (`GET /DFe/PrimeiroNSU/{data}`) e começa nele: o que chegou antes fica fora. A data é a de chegada ao ADN, quase
  sempre a da emissão (a nota enviada com atraso cai no dia em que chegou). Dia sem documento sai com código 4 e a frase pede
  outro dia; depois que o cursor andou, `--desde` é recusado (código 2): o cursor nunca volta. A API (`"desde"` no corpo do
  `POST /recebidas/sincronizar`) e o MCP (`desde` em `sincronizar_nfse_recebidas`) fazem o mesmo; a resposta traz `comeco`.
* **A espera de uma hora.** Quando a fila está em dia o ADN manda esperar uma hora: o comando diz até que horas (horário de
  Brasília) e, antes da hora, nem chama a rede. "Ainda não é hora" sai com código 0.
* **O que fica no disco**, dentro da `[notas].pasta`, separado das notas emitidas:

  ```
  <pasta>/recebidas/<AAAA>/<MM>/<chave>-nfse.xml                          a NFS-e
  <pasta>/recebidas/<AAAA>/<MM>/<chave>-<codigo>-<seq>-evento.xml         um evento da nota (101101 e' o cancelamento)
  <pasta>/recebidas/outros/<NSU>-<tipo>.xml                               o que nao tem chave valida ou nao abriu (nada se perde)
  <pasta>/recebidas/indice.json                                           uma linha por nota
  <pasta>/recebidas/cursor-<ambiente>-<documento>.json                    de onde a proxima busca continua
  ```

  `AAAA/MM` são o ano e o mês do `AAMM` da chave. Os documentos e o índice são gravados antes do cursor: uma queda no meio
  repete o lote, sem duplicar nada e sem pular nenhum NSU. Cursor ilegível é erro (nada é apagado nem recomeçado do zero).
* **Cancelamento.** O evento de cancelamento (também por substituição, deferido pela análise fiscal e por ofício) põe a nota
  como cancelada ou substituída, e ela não volta a autorizada. O evento que chega antes da nota fica guardado e vale quando
  ela chega. Se a chave é de uma nota da pasta de **emitidas** (emitida por este programa), a situação dela lá também muda,
  como no `rustnf notas atualizar`.
* **Nota emitida por outro meio.** Se a empresa emitiu uma nota por outro sistema e a DPS dela usou a série do `[emitente]`
  com um número que a pasta ainda não conhece, o comando avisa que a próxima emissão pode ser recusada por número já usado
  (E0014) e como ajustar (`rustnf notas numero --proximo`). **A numeração não é alterada sozinha.**
* **Códigos de saída:** 0 ok (inclusive "ainda não é hora"), 2 uso ou entrada, 3 recusa do ADN ou do certificado, 4 sem
  resposta do ADN, 1 o resto. `--json` troca a saída em todos.

A mesma operação sai pela [API HTTP](#api-http) (`POST /recebidas/sincronizar`, `GET /recebidas`, `GET /recebidas/{chave}`,
`GET /recebidas/cursor`) e pelo [MCP](#mcp) (`sincronizar_nfse_recebidas`, `listar_nfse_recebidas`, `mostrar_nfse_recebida`);
as três exigem `--permitir-emissao` e o Bearer. Foi conferida contra os manuais oficiais do ADN e com transporte de teste;
**nenhuma chamada ao ADN real foi feita** (veja [Estado](#estado)). Se você testar na produção restrita, o relato é
bem-vindo. O programa para Windows tem a opção **Serviços (recebidas)** na tela Notas (veja abaixo).

**Pelo programa para Windows:** em Notas, escolha **Serviços (recebidas)**. A lista mostra, para cada nota, a data e a
competência, a outra parte (o prestador, quando você contratou o serviço; o cliente, quando a nota foi emitida em seu nome), o
valor, o seu papel (**Contratado**, **Em seu nome** ou **Intermediário**) e a situação (autorizada, cancelada ou substituída), com
busca por nome, CPF/CNPJ, número ou chave e filtro por papel: "Serviços que você contratou", "Emitidas fora deste programa" e
"Como intermediário". **Buscar notas novas** pede as notas ao ADN e diz em palavras o que veio; se ele mandou esperar, o botão
fica desligado e a tela mostra até que horas (a espera é da biblioteca: a tela nunca a contorna). Se há nota emitida em seu nome
por outro sistema com a DPS de número igual ou maior que o próximo, o **aviso da numeração** aparece antes de tudo, com o que
fazer; o botão **Continuar do número N** pergunta e ajusta a numeração (a mesma operação de Configurações > Notas e DANFSe). O
detalhe mostra quem emitiu, o tomador, o serviço, os valores, o intermediário, os eventos e a situação, e **Abrir o DANFSe**
gera o PDF (com a marca de cancelada ou de substituída). A tela só lê: nenhum evento é registrado no ADN.

## NF-e (modelo 55)

A NF-e usa a mesma camada de aplicação da NFS-e (`crates/rustnf-app`): o mesmo arquivo de configuração, o mesmo
certificado A1 e a mesma senha no cofre, a mesma pasta de notas e a mesma gravação atômica. A biblioteca monta, assina,
envia e entende a resposta da SEFAZ; a linha de comando `rustnf nfe` completa o pedido com a configuração, numera pela
pasta, guarda o que a SEFAZ devolve e diz o resultado em palavras.

Foi conferida com transporte de teste e com um servidor de teste local, e uma NF-e simples de venda interna foi autorizada,
cancelada e consultada na homologação de uma SEFAZ (29/11/2026); o resto segue sem prova real, e a homologação é o
lugar de tentar (veja [Estado](#estado)). A NF-e também tem API HTTP e MCP no mesmo servidor (veja [NF-e pela API](#nf-e-pela-api) e o [MCP](#mcp)); **o programa para Windows emite a NF-e por um assistente de cinco passos** (veja [Nova NF-e](#nova-nf-e-assistente-de-venda)). A NFC-e (modelo 65) tem a sua seção, [NFC-e (modelo 65)](#nfc-e-modelo-65): o `rustnf nfe` recusa o pedido do modelo 65 e diz que ele se emite por `rustnf nfce`.

### Passo a passo

1. **Configure.** No mesmo `rustnf.toml` da NFS-e, acrescente a seção `[nfe]` com a UF, a inscrição estadual, o regime
   (`crt`) e o endereço do emitente (o CNPJ, o nome e o município continuam sendo os do `[emitente]`, e o certificado é o
   do `[sefin].pfx`):

   ```toml
   [nfe]
   uf = "SP"
   ie = "111111111111"
   crt = 1                      # 1 Simples Nacional, 3 regime normal, 4 MEI
   [nfe.endereco]
   logradouro = "Rua das Flores"
   numero = "100"
   bairro = "Centro"
   municipio = "Sao Paulo"
   cep = "01001000"
   ```

   O ambiente começa em **homologação** (`tpAmb` 2): a nota de teste não vale. A senha do certificado vai para o cofre
   com `rustnf senha guardar`, como na NFS-e. O arquivo de exemplo, com todos os campos, é
   [`crates/rustnf-cli/exemplos/rustnf.toml`](crates/rustnf-cli/exemplos/rustnf.toml).
2. **Escreva o pedido** em JSON (campos em [docs/NFE_PEDIDO.md](docs/NFE_PEDIDO.md)). O que o pedido não traz vem da
   configuração: o emitente, a UF, o ambiente, a série, o número (o próximo da pasta), o `cNF` e a data de emissão.
3. **Confira, sem rede e sem gastar número:** `rustnf nfe conferir pedido.json`. Diz "ok" ou a recusa com o campo e o
   código da rejeição que a SEFAZ devolveria, e mostra os avisos (por exemplo, PIS e COFINS que não combinam com o
   regime). `rustnf nfe montar pedido.json` escreve só o XML, sem assinar. Com `--previsao` (60 dias, ou `--previsao 90`)
   diz também o que muda para essa nota pelo calendário das Notas Técnicas: em que data, em que ambiente e por qual
   rejeição ela passa a ser recusada.
4. **Veja se o serviço está no ar:** `rustnf nfe status`.
5. **Emita em homologação:** `rustnf nfe emitir pedido.json --senha-env SENHA_A1`. A NF-e assinada é gravada na pasta
   como **pendente antes** de ir à rede; a resposta da SEFAZ fecha a nota (`autorizada`, `denegada`) ou, se foi
   rejeitada, tira a nota da pasta e devolve o número.
6. **Gere o DANFE:** `rustnf nfe danfe --chave <chave>` grava o PDF ao lado do XML, na pasta de notas.
7. **Se a conexão cair no meio:** a nota fica `pendente` e o comando sai com código 4. **Não emita outra nota no lugar:**
   rode `rustnf nfe pendentes --retomar`. Ele consulta a mesma chave e, se a SEFAZ diz que nunca recebeu, reenvia a mesma
   NF-e assinada que está na pasta. Não nasce nota gemea.
8. **Cancele ou corrija:** `rustnf nfe cancelar --chave <chave> --justificativa "..."` (de 15 a 255 caracteres; o prazo é o
   da legislação da UF) e `rustnf nfe corrigir --chave <chave> --texto "..."` (carta de correção: a sequência 1, 2, 3 sai da
   pasta, e **a carta nova substitui as anteriores**, então o texto leva todas as correções que ainda valem).
   **Comprove a entrega (facultativo):** `rustnf nfe entrega comprovar --chave <chave> --imagem assinatura.png --documento
   <documento de quem recebeu> --nome "..."` registra o Comprovante de Entrega (110130) no Ambiente Nacional; quando a
   mercadoria não foi entregue, `rustnf nfe entrega insucesso --chave <chave> --imagem foto.jpg --motivo recusa` registra o
   Insucesso na Entrega (110192) na SVRS. A imagem **não vai à SEFAZ**: vai só o hash dela, e quem guarda a imagem é a
   empresa. `rustnf nfe entrega cancelar --chave <chave> --tipo comprovante|insucesso` desfaz o evento; a NF-e com um deles
   valendo só se cancela depois disso (rejeição 826).
9. **Número pulado:** `rustnf nfe notas numero` mostra o próximo e os números pulados; os que não vão mais ser usados se
   inutilizam com `rustnf nfe inutilizar --inicio 2 --fim 3 --justificativa "..."`. Em AC, BA e SP isso acabou em novembro de
   2026: o número pulado fica como está, e a numeração segue do seguinte.

Só depois de tudo certo em homologação troque o ambiente (`--ambiente producao`, `RUSTNF_NFE_AMBIENTE` ou
`[nfe].ambiente`): a partir daí cada nota tem valor fiscal.

### Comandos

| comando | o que faz |
|---|---|
| `rustnf nfe montar` | monta o XML da NF-e a partir do pedido (sem assinar, sem rede, sem gastar número) |
| `rustnf nfe conferir` | confere as regras do MOC e das Notas Técnicas e mostra os avisos; com `--previsao`, o que muda para a nota nos próximos dias; sem rede |
| `rustnf nfe explicar` | explica um código de retorno da SEFAZ (`cStat`): o que houve com a nota e o que fazer a seguir; sem rede |
| `rustnf nfe ncm` | procura o NCM do produto pela descrição (`rustnf nfe ncm camiseta algodão`) ou diz se um código vale, na tabela oficial da NCM em uso; sem rede. Para um código, mostra também o que a LC 214 diz dele (o item dos anexos e as classificações do IBS/CBS sugeridas; `lc214` no JSON, o mesmo da API e do MCP). `--atualizar` baixa a tabela do Portal Único Siscomex e, se for mais nova que a em uso, grava em `tabelas/ncm.json` na pasta de notas e passa a usá-la (na parada programada do portal, das 01:00 às 03:00, nada muda) |
| `rustnf nfe emitir` | completa, confere, monta, assina, grava como pendente, envia e grava o resultado. O pedido com o `numero` e a `serie` de uma nota em EPEC que a SEFAZ recusou é a **correção** dela: sai com a mesma chave e a mesma data, e só muda o que o EPEC não registrou |
| `rustnf nfe consultar` | consulta a NF-e pela chave e põe a nota da pasta em dia com o que a SEFAZ diz |
| `rustnf nfe cancelar` | cancela a NF-e (evento 110111) |
| `rustnf nfe corrigir` | registra uma carta de correção (evento 110110), com a sequência tirada da pasta; a carta anterior cuja resposta se perdeu vai para a pasta e a mensagem traz o texto dela |
| `rustnf nfe entrega comprovar` / `insucesso` / `cancelar` | os eventos de entrega do emitente (facultativos): Comprovante de Entrega (110130), Insucesso na Entrega (110192) e o cancelamento de cada um (110131 e 110193); a sequência, o evento valendo e o protocolo saem da pasta; a imagem vira o hash |
| `rustnf nfe inutilizar` | inutiliza uma faixa de numeração (a UF que acabou com o serviço devolve o erro sem chamar a rede) |
| `rustnf nfe status` | o estado do serviço da SEFAZ (ou da SVC, com `--svc`) |
| `rustnf nfe epec` | emite em contingência EPEC: registra o evento no Ambiente Nacional; a mesma NF-e é transmitida depois. Se a venda tinha uma NF-e que ficou sem resposta, `--substitui <chave>` (a chave dela, da lista de `pendentes`): o EPEC sai com o próximo número livre, como o Manual de Contingência manda, e a nota sem resposta nunca mais é reenviada |
| `rustnf nfe pendentes` | lista as notas pendentes e em EPEC; com `--retomar`, consulta, reenvia a mesma NF-e ou transmite a do EPEC (registrando-o de novo, se a SEFAZ não o tem). Só vão à SEFAZ as notas do ambiente configurado. A nota que um EPEC substituiu só é consultada, e a retomada diz o que fazer com ela: **cancelar** (se a SEFAZ a autorizou) ou **inutilizar** o número (se a SEFAZ não a tem, e então `rustnf nfe inutilizar` aceita esse número). Em AC, BA e SP não se inutiliza mais: retomada de novo 1 hora depois, a nota que a SEFAZ não tem sai da pasta e o número fica pulado |
| `rustnf nfe danfe` | gera o DANFE em PDF do XML ou de uma nota da pasta (`--chave`) |
| `rustnf nfe recebidas sincronizar` / `listar` / `baixar` / `manifestar` / `cursor` | as NF-e recebidas (distribuição de DF-e) e a manifestação do destinatário; veja [Documentos recebidos](#documentos-recebidos) |
| `rustnf nfe notas listar` / `exportar` / `reindexar` / `numero` | a pasta de notas da NF-e, como `rustnf notas` na NFS-e; `listar --situacao inutilizada` lista as faixas |

Opções das ações que falam com a SEFAZ: `--pfx`, `--senha-env` ou `--senha-stdin` (ou a senha do cofre), `--ambiente
homologacao|producao`, `--json`. A NF-e é sempre assinada em SHA-1 (o único algoritmo que o esquema da NF-e aceita), então
não há `--assinatura`. Códigos de saída de `rustnf nfe`:

| código | significado |
|---|---|
| 0 | nota autorizada, evento registrado, faixa inutilizada, serviço em operação, retomada sem pendência |
| 2 | erro de uso ou de entrada (opção errada, JSON inválido, falta de configuração, número já gasto) |
| 3 | recusa de regra: o pedido que a conferência recusa, nota rejeitada ou denegada, cancelamento fora do prazo; na consulta, a nota cancelada |
| 4 | sem resposta da SEFAZ ou serviço parado: a nota **pode** ter sido autorizada; consulte, nunca emita outra |

Com `--json`, o resultado completo sai no stdout mesmo quando o código de saída é 3 ou 4.

### Tabela da `[nfe]`

Campo desconhecido é recusado e os valores são conferidos, com a seção e o campo no erro. O que a NF-e compartilha com
a NFS-e **não** se repete aqui: o CNPJ ou CPF e o nome (`[emitente]`), o município (`[emitente].municipio`, que também é o
`cMun` do endereço quando `[nfe.endereco].cod_municipio` está vazio e o `cMunFG`), o certificado (`[sefin].pfx` e o cofre
da senha), a folga do relógio (`[sefin].folga_relogio_s`, tirada do `dhEmi` que o pedido não traz) e a pasta
(`[notas].pasta`, com a subpasta `nfe/`). O ambiente, a série, o tempo limite e o canhoto têm campo próprio porque a NFS-e
usa outro serviço, outra numeração e outro documento.

| campo | o que é | padrão |
|---|---|---|
| `ambiente` | `homologacao` ou `producao`; variável `RUSTNF_NFE_AMBIENTE` | `homologacao` |
| `uf` | sigla da UF do emitente: escolhe o autorizador e vai no `cUF` da chave | (obrigatório para emitir) |
| `ie` | inscrição estadual, só dígitos | vazio |
| `crt` | 1 Simples Nacional, 2 Simples com excesso de sublimite, 3 regime normal, 4 MEI | 0 (a emissão recusa) |
| `regime_pis_cofins` | `cumulativo` ou `nao_cumulativo` (CRT 3): liga o aviso de CST ou alíquota que não combina | vazio |
| `ibscbs_regular_desde` | `AAAA-MM-DD`: o dia em que começa a valer a opção do Simples (CRT 1 ou 2) por recolher o IBS e a CBS no regime regular (LC 214/2025, art. 41, § 3º). Da data em diante a nota leva o `tpRegimeIBSCBS` 1, e o item leva `ibscbs`. O contador sabe a data | vazio (não optou) |
| `serie` | série da NF-e, de 0 a 999; variável `RUSTNF_NFE_SERIE` | `1` |
| `contingencia` | `normal` ou `svc` (SEFAZ Virtual de Contingência, `tpEmis` 6 ou 7 conforme a UF); variável `RUSTNF_NFE_CONTINGENCIA` | `normal` |
| `motivo_contingencia` | de 15 a 255 caracteres; obrigatório com `svc` e usado no EPEC | vazio |
| `fantasia` | nome fantasia (`xFant`) | vazio |
| `tempo_limite_s` | tempo limite de cada chamada, em segundos; variável `RUSTNF_NFE_TEMPO_LIMITE` | 60 |
| `tentativas_retorno` | consultas do recibo de um lote que segue em processamento | 5 |
| `intervalo_retorno_s` | espera entre elas (a SEFAZ rejeita consulta em rajada) | 3 |
| `canhoto` | canhoto de recebimento no DANFE | `true` |
| `ca_pem` | arquivo PEM com uma raiz de confiança a mais (servidor de teste seu ou homologação própria) | vazio |
| `[nfe.urls]` | endereços que trocam os da tabela oficial, por serviço: `status`, `autorizacao`, `retorno`, `consulta`, `eventos`, `inutilizacao`, `distribuicao` (`https`, ou `http` só no próprio computador; em produção, só `.gov.br`). O endereço oficial vale para o autorizador do emitente, e não desvia o que vai ao Ambiente Nacional, à SVC ou à SVRS; o de um servidor de teste vale para tudo | vazio |
| `[nfe.endereco]` | `logradouro`, `numero`, `complemento`, `bairro`, `cod_municipio`, `municipio`, `cep`, `fone` | vazio |

### Pasta de notas da NF-e

Dentro da mesma `[notas].pasta` da NFS-e, separada dela (a NFS-e não lê a subpasta `nfe/` e a NF-e não toca nos arquivos
da NFS-e, nem nos da versão 0.4.0):

```
<pasta>/nfe/<AAAA>/<MM>/<chave>-procNFe.xml                     o nfeProc: autorizada ou denegada
<pasta>/nfe/<AAAA>/<MM>/<chave>-NFe.xml                         a NF-e assinada, gravada ANTES de ir à rede (pendente)
<pasta>/nfe/<AAAA>/<MM>/<chave>-<tipo>-<seq>-procEventoNFe.xml  cada evento registrado (cancelamento, carta, EPEC)
<pasta>/nfe/inutilizacao/<AAAA>/<serie>-<ini>-<fim>-procInutNFe.xml   cada faixa inutilizada (a de homologação: `<fim>-homologacao-procInutNFe.xml`)
<pasta>/nfe/puladas/<chave>-NFe.xml                             a NF-e que um EPEC substituiu e a SEFAZ não tem, em AC, BA e SP
<pasta>/nfe/indice.json                                         uma linha por nota e por faixa
<pasta>/nfe/estado.json                                         o último número consumido em cada série, um por ambiente
<pasta>/nfe/<AAAA>/<MM>/<chave>-procNFe.pdf                     o DANFE, quando já foi gerado (não entra no índice)
```

A situação no índice é `autorizada`, `denegada`, `cancelada`, `pendente`, `inutilizada` (as faixas) ou `epec`. As
gravações são atômicas (arquivo temporário e `rename`) e protegidas por uma trava; o nome de cada arquivo vem só da
chave de acesso conferida.

**Regras de numeração** (a fonte é o MOC 7.00, que o repositório lista em `docs/FONTES.md`):

* Nota **autorizada** ou **denegada** gasta o número: a SEFAZ o guarda e recusa outro igual (Anexo I, regras 2B08-10 e
  2B08-20, rejeição 539 para o mesmo número com outra chave; 2B08-40, rejeição 205, para a denegada). A nota cancelada
  também continua gastando o número (2B08-30, rejeição 218).
* Nota **rejeitada** não gasta: a regra de duplicidade só olha a NF-e "já cadastrada", e o MOC (Visão Geral, 4.2, consumo
  indevido) manda corrigir a causa e reenviar. A rejeitada sai da pasta e o número volta a ficar livre. O MOC não diz isso
  numa frase só: é o que as duas regras juntas mostram.
* Número **pulado**, que não vai mais ser usado, se **inutiliza** (Visão Geral, 5.3; a rejeição 206 vale para quem tentar
  emiti-lo depois, regra 3B08-100). Em AC, BA e SP o pedido não se aplica mais (Ajustes SINIEF 38/2026 e 40/2026): o número
  fica sem nota, o programa não o reaproveita e nada se envia.
* Nota **pendente** (enviada sem resultado) conta como gasta até se saber: ela pode ter sido autorizada. Por isso a
  NF-e assinada é gravada antes do envio.
* **Emissões ao mesmo tempo** na mesma pasta (duas janelas, vários processos, computadores numa pasta de rede) levam números seguidos.
  **Pasta sincronizada por nuvem (OneDrive, Dropbox, Google Drive) serve para UM computador emitir:** a trava não atravessa a sincronização, e
  dois computadores usariam o mesmo número. As Configurações avisam quando a pasta é uma dessas. Sem `numero` no pedido,
  a nota que perdeu o número para outra emissão é montada e assinada de novo com o seguinte. O `numero` que o pedido traz
  nunca muda: ocupado, é recusado.
* **Homologação e produção têm numeração separada**, na mesma pasta e na mesma série: a nota de teste não gasta o número
  da produção. A pasta das versões até a 0.51 se separa sozinha na primeira gravação: a homologação continua de onde estava
  e a produção recebe de volta só os últimos números que foram de notas de teste. Na dúvida (número sem nota na
  pasta, como o de uma resposta 539) a produção fica onde estava: número pulado não causa recusa, repetido a SEFAZ recusa.
* Quando a SEFAZ responde 539 (o número já foi autorizado com outra chave), o número é consumido sem nota na pasta: a nota
  que vale é a outra.

### Documentos recebidos

As NF-e que OUTRAS empresas emitiram contra o CNPJ do `[emitente]` (a empresa é a destinatária) se baixam do Ambiente
Nacional pela distribuição de DF-e (`NFeDistribuicaoDFe`, NT 2014.002). A mesma camada de aplicação, a mesma pasta de notas
e o mesmo certificado A1 servem: `rustnf nfe recebidas ...`. Foi conferido com transporte de
teste e com um servidor de teste local; a chamada ao Ambiente Nacional real é o que o teste real prova (veja
[Estado](#estado)). O programa para Windows tem a opção **Recebidas (compras)** na tela Notas (veja abaixo).

**Pelo programa para Windows:** em Notas, escolha **Recebidas (compras)**. A lista mostra, para cada nota, a data, o
fornecedor (nome e CNPJ), o valor, o que aconteceu com a nota (autorizada, cancelada pelo emitente, uso negado) e o que a empresa já
respondeu (sem resposta, ciência, confirmada, desconhecida, não realizada). **Buscar notas novas** pede ao Ambiente Nacional as
notas novas e diz em palavras o que veio; se ele mandou esperar, o botão fica desligado e a tela mostra até que horas (a espera é da
biblioteca: a tela nunca a contorna). Na nota só com o resumo, **Baixar a nota completa** registra a **ciência da operação** (um
evento fiscal; em produção pede a marcação "Entendo que...") e traz a nota, com o mesmo detalhe e o mesmo DANFE da NF-e emitida.
**Responder à nota** oferece as quatro respostas ("Recebi a mercadoria, está certo", "Vi a nota, ainda vou conferir", "Não comprei
isto", "Comprei, mas a venda não aconteceu", esta com justificativa de 15 a 255 caracteres) e já desliga as que o Ambiente Nacional
recusaria. **O programa não calcula o prazo da resposta**: quem o confere é o Ambiente Nacional.

Passo a passo:

1. **Configure** o mesmo `rustnf.toml` da emissão (`[emitente].cnpj`, `[nfe].uf` e `[nfe].ambiente`; o certificado é o do
   `[sefin].pfx`). Comece em `homologacao`: cada ambiente tem o seu cursor e os seus NSU.
2. **Baixe o que há:** `rustnf nfe recebidas sincronizar`. Ele lê a fila do último NSU até o fim, de 50 em 50 documentos, e
   diz quantos documentos vieram e de que tipo. **Antes de a empresa manifestar, o Ambiente Nacional entrega só o resumo
   (`resNFe`) de cada nota**, o suficiente para saber quem emitiu, quanto vale e decidir.
3. **Veja a lista:** `rustnf nfe recebidas listar` (só lê a pasta; `--situacao`, `--busca`, `--json`).
4. **Manifeste:** `rustnf nfe recebidas manifestar --chave <chave> --tipo ciencia`. **A manifestação é um evento fiscal:**
   ela é assinada com o certificado da empresa e registrada no Ambiente Nacional; vale a última manifestação conclusiva e
   não há como desfazer. Os tipos são `ciencia` (210210, ainda não conclusiva), `confirmacao` (210200), `desconhecimento`
   (210220) e `nao-realizada` (210240, com `--justificativa` de 15 a 255 caracteres).
5. **Baixe a nota completa.** Depois de uma manifestação de ciência, confirmação ou operação não realizada, a próxima
   `sincronizar` traz o `procNFe`; `rustnf nfe recebidas baixar --chave <chave>` busca uma só, e com `--ciencia` dá a
   ciência antes se a nota ainda não tem manifestação. O desconhecimento da operação NÃO libera a nota completa (NT
   2014.002 v1.02d, item 3, texto do serviço e nota 1 da tabela de documentos).
6. **Respeite a espera.** Quando a fila acaba, o Ambiente Nacional manda esperar uma hora; consulta antes disso, ou repetida,
   leva o bloqueio 656 (também por uma hora). O programa grava a hora no cursor e, antes dela, responde quando tentar
   **sem chamar a rede** (saída 0: esperar não é falha). Não apague o cursor para "recomeçar": é o caminho do 656.

```
<pasta>/nfe/recebidas/<AAAA>/<MM>/<chave>-resNFe.xml                       o resumo (só ele, até a empresa manifestar)
<pasta>/nfe/recebidas/<AAAA>/<MM>/<chave>-procNFe.xml                      a NF-e completa
<pasta>/nfe/recebidas/<AAAA>/<MM>/<chave>-<tipo>-<seq>-procEventoNFe.xml   evento completo (de terceiros ou a sua manifestação)
<pasta>/nfe/recebidas/<AAAA>/<MM>/<chave>-<tipo>-<seq>-resEvento.xml       resumo de evento
<pasta>/nfe/recebidas/outros/<NSU>-...                                     o que não tem chave de NF-e ou não abriu
<pasta>/nfe/recebidas/indice.json                                          uma linha por NF-e recebida
<pasta>/nfe/recebidas/cursor-<ambiente>-<documento>.json                   o cursor de NSU de cada ambiente e interessado
```

`<AAAA>/<MM>` são o ano e o mês da chave (o da emissão). Fica separada das notas emitidas: a pasta e a configuração da
versão 0.4.0 continuam sendo lidas como estavam, e `rustnf nfe notas reindexar` não enxerga os recebidos. A situação no
índice é `resumo`, `completa`, `ciencia`, `confirmada`, `desconhecida`, `nao_realizada`, `cancelada` (o emitente cancelou) ou
`denegada`; a manifestação que o índice guarda é a que passou por este programa ou voltou na distribuição.

**Quando o cursor anda.** A cada lote, o programa grava os documentos e o índice e SÓ ENTÃO o cursor (cada gravação é atômica
e protegida por trava). Uma queda no meio deixa o cursor no lote anterior: a próxima `sincronizar` pede o mesmo lote e regrava
os mesmos arquivos (o nome vem da chave, então repetir não duplica nada). O NSU que falta no meio do lote é buscado um a um
pela biblioteca (`consNSU`), e o documento que não abriu fica guardado e é relido na vez seguinte.

| comando | o que faz | usa a rede |
|---|---|---|
| `rustnf nfe recebidas sincronizar` | baixa do último NSU ao fim da fila (`--lotes N`, padrão 20), respeitando a espera e o bloqueio | sim |
| `rustnf nfe recebidas listar` | lista as NF-e recebidas da pasta (`--situacao`, `--busca`, `--json`) | não |
| `rustnf nfe recebidas baixar` | baixa a NF-e de uma `--chave`; `--ciencia` registra a ciência antes, se preciso | sim (a ciência é evento fiscal) |
| `rustnf nfe recebidas manifestar` | `--chave`, `--tipo ciencia\|confirmacao\|desconhecimento\|nao-realizada`, `--justificativa` | sim (**evento fiscal**) |
| `rustnf nfe recebidas cursor` | o último NSU, quando se pode consultar de novo e o que não abriu | não |

Códigos de saída: 0 ok (inclusive "ainda não é hora de consultar"), 2 uso ou entrada, 3 recusa (bloqueio 656, rejeição, nota
não localizada ou só o resumo, manifestação recusada), 4 sem resposta ou serviço parado do Ambiente Nacional. O endereço do
servidor de teste seu vai em `[nfe.urls].distribuicao` (e `eventos`, para a manifestação).

## NFC-e (modelo 65)

A NFC-e é a nota do cupom de varejo: a venda ao consumidor no balcão, com o DANFC-e (o cupom) e um QR Code. Ela usa a mesma
camada de aplicação, o mesmo arquivo de configuração, o mesmo certificado A1 e a mesma senha no cofre da NF-e, mas tem
**numeração própria**, prazos próprios e o CSC. A biblioteca monta, assina, envia e desenha o cupom; a linha de comando
`rustnf nfce` completa o pedido com a configuração, numera pela pasta, guarda o que a SEFAZ devolve, diz o resultado em
palavras e avisa o que falta enviar ao fechar o caixa.

Foi conferida com transporte de teste e com um servidor de teste local; a NFC-e aceita por uma SEFAZ real, com o CSC de
verdade, e o cupom numa impressora real são o que o teste real prova (veja [Estado](#estado)). No programa para Windows a NFC-e é o
[Caixa](#caixa-nfc-e); a API HTTP e o MCP estão em [NFC-e pela API](#nfc-e-pela-api).

| | NFS-e | NF-e (55) | NFC-e (65) |
|---|---|---|---|
| para que serve | serviço | venda de mercadoria entre empresas ou a consumidor | venda de varejo presencial ao consumidor |
| comando | `rustnf emitir` | `rustnf nfe ...` | `rustnf nfce ...` |
| pasta de notas | `<pasta>/` | `<pasta>/nfe/` | `<pasta>/nfce/` |
| numeração | a da DPS | por série, própria | por série, **própria** (a série 1 do 65 não é a série 1 do 55) |
| envio | Sefin Nacional | SEFAZ da UF (lote síncrono) | SEFAZ da UF, **sempre síncrono** |
| QR Code | não | não (só com `tpImp` 6) | **sim**: versão 3 (padrão, sem CSC) ou versão 2 (com CSC) |
| sem internet | — | SVC ou EPEC | **contingência off-line** (`tpEmis` 9): a nota vai depois, com prazo |
| impressão | DANFSe | DANFE | **DANFC-e** (PDF de bobina de 80 ou 58 mm, ou bytes ESC/POS) |

### Passo a passo (do CSC ao fechamento do caixa)

Tudo em homologação primeiro: a nota de homologação não vale. Os mesmos `[emitente]`, `[nfe]` (UF, IE, CRT, endereço) e
`[sefin].pfx` da NF-e servem; o que é só da NFC-e fica em `[nfce]` (exemplo em `crates/rustnf-cli/exemplos/rustnf.toml`).

1. **Escolha o QR Code.** O padrão é a versão 3, que não pede CSC: não precisa fazer nada. Se a SEFAZ da sua UF ainda exige a
   versão 2, ela lhe dá um **CSC** (um código de 16 a 36 letras e números) e um **idCSC** (um número). Ponha o idCSC no
   arquivo e use `qr_versao = 2`:

   ```toml
   [nfce]
   qr_versao = 2
   id_csc = "1"
   ```

2. **Guarde o CSC no cofre do sistema** (nunca no arquivo, nunca na linha de comando): o CSC vem de uma linha do stdin ou de
   uma variável de ambiente que você apaga depois.

   ```
   echo CODIGO-QUE-A-SEFAZ-DEU | rustnf nfce csc guardar            # ou: --csc-env MINHA_VARIAVEL
   rustnf nfce csc testar                                             # diz se há CSC guardado para o ambiente e o idCSC; nunca o mostra
   rustnf nfce csc apagar
   ```

   O item do cofre é próprio do emitente, do ambiente e do idCSC: trocar de ambiente ou de idCSC não enxerga o CSC do outro.
   Com `qr_versao = 2` e sem CSC guardado, `rustnf nfce emitir` recusa **antes de numerar** qualquer nota.

3. **Emita.** O pedido é o da NF-e (`docs/NFE_PEDIDO.md`), sem destinatário e sem `modelo` (o 65 vem sozinho):

   ```
   rustnf nfce emitir pedido.json --danfce       # grava a nota e o cupom em PDF na pasta de notas
   ```

   Se a resposta da SEFAZ se perder, a nota fica **pendente** com a mesma chave: nunca emita outra no lugar.
   `rustnf nfce pendentes --retomar` a consulta e, se a SEFAZ diz que não a recebeu, reenvia a MESMA nota.

4. **Sem internet: emita off-line.** `rustnf nfce emitir pedido.json --offline --danfce` assina e guarda a nota como pendente
   (`tpEmis` 9), **sem falar com a SEFAZ**, e diz até quando você tem para transmiti-la. Entregue o cupom ao consumidor (o
   DANFC-e da off-line sai com as mensagens do Manual; a via do estabelecimento sai com `rustnf nfce danfce <chave>
   --via-estabelecimento --pdf via.pdf`). Quando a internet voltar: `rustnf nfce pendentes --retomar`.
   `--offline-se-necessario` pergunta antes ao serviço de status da NFC-e: se ele não responde, emite off-line; se responde,
   envia. Depois de **enviar** sem resposta a nota nunca vira off-line (seria uma segunda nota para o mesmo cupom): fica
   pendente e se retoma.

5. **Ao fechar o caixa**, rode `rustnf nfce pendentes --fechar-caixa`. Ele lista, em palavras, cada NFC-e que ainda depende da
   SEFAZ e sai com **código 4** se houver alguma (para um script de fechamento detectar). Ele diz a ação e o prazo ("rode
   `rustnf nfce pendentes --retomar` com internet antes de 05/10/2026 23:59"); prazo vencido ou a menos de uma hora aparece
   em destaque (`!!`). Com `--retomar` na mesma chamada, ele transmite e só então confere o que sobrou.

6. **Cancele** com `rustnf nfce cancelar --chave ... --justificativa "..."`. Antes de enviar, o programa avisa se o prazo
   nacional de 24 horas depois da autorização já acabou (o aviso nunca bloqueia: a SEFAZ da UF é quem decide e responde 501
   se recusar).

### Comandos

| comando | o que faz |
|---|---|
| `rustnf nfce csc guardar` / `testar` / `apagar` | o CSC no cofre do sistema; nunca por argumento, nunca mostrado |
| `rustnf nfce emitir` | completa, confere, monta, assina (com o QR Code da configuração), grava como pendente, envia e grava o resultado; `--offline`, `--offline-se-necessario`, `--danfce` |
| `rustnf nfce consultar` | consulta a NFC-e pela chave e põe a nota da pasta em dia |
| `rustnf nfce cancelar` | cancela (evento 110111), com o aviso do prazo antes de enviar |
| `rustnf nfce pendentes` | lista o que falta enviar, com o prazo; `--retomar` consulta, reenvia ou transmite a off-line; `--fechar-caixa` sai com 4 se sobrar pendente |
| `rustnf nfce status` | o estado do serviço de autorização da NFC-e da UF |
| `rustnf nfce danfce <chave \| arquivo.xml>` | grava o DANFC-e como arquivo: `--pdf arq.pdf` ou `--escpos arq.bin`, `--largura 80\|58`, `--colunas 48\|42\|32`, `--resumido`, `--via-estabelecimento`, `--tributos-por-item` ou `--sem-tributos-por-item`; avisa no stderr quando os preços saem sem o IBS, a CBS e o IS que a nota soma; **nunca fala com impressora** |

Os códigos de saída são os de `rustnf nfe` (0, 2, 3 e 4) e, com `--fechar-caixa`, o 4 também significa "ainda há nota
pendente". Opções das ações que falam com a SEFAZ: `--pfx`, `--senha-env` ou `--senha-stdin` (ou a senha do cofre),
`--ambiente homologacao|producao` (o de `[nfce].ambiente`), `--json`.

### Tabela da `[nfce]`

| campo | padrão | o que é |
|---|---|---|
| `ambiente` | `homologacao` | `homologacao` ou `producao`: o `tpAmb` e a SEFAZ da NFC-e |
| `serie` | `1` | série do 65, de 0 a 999 (sequência própria) |
| `qr_versao` | `3` | 3 (sem CSC) ou 2 (com CSC) |
| `id_csc` | vazio | idCSC, de 1 a 6 dígitos; obrigatório com `qr_versao = 2` |
| `largura_danfce` | `80` | bobina do cupom: 80 ou 58 mm |
| `colunas_escpos` | `0` | 0 = pela largura (48 ou 32), ou 48, 42, 32 |
| `tributos_por_item` | `false` | `true` = a CBS, o IBS e o IS de cada item no cupom, "meramente informativos" (facultativo no Manual 6.1) |
| `motivo_offline` | vazio | `xJust` da off-line (15 a 255 caracteres); vazio = texto padrão |

### Pasta de notas da NFC-e

`<pasta>/nfce/` tem o mesmo desenho de `<pasta>/nfe/` (um XML por nota em `AAAA/MM/`, `indice.json`, `estado.json`), com
**índice e numeração só do modelo 65**: nada do que a NF-e guardou é lido nem mudado. As regras de gasto do número são as da
NF-e: autorizada, denegada e cancelada **gastam** o número; a rejeitada **não gasta** (é a inferência já documentada para a
NF-e). Uma exceção da off-line: a NFC-e emitida off-line que a SEFAZ **rejeita** na transmissão **não sai da pasta** nem
libera o número (o cupom já está com o consumidor): ela fica pendente, com a recusa (`cStat` e motivo) anotada no índice e
mostrada por `pendentes`. **Para corrigi-la**, emita de novo o pedido corrigido com o `numero` e a `serie` da nota recusada
(e sem `emissao`): ela sai com a mesma chave, a mesma data e a mesma contingência, como manda o Ajuste SINIEF 19/16
(cláusula 11ª, § 1º, III). A quantidade, o preço e o desconto de cada item, a base e o valor do ICMS e o consumidor não podem
mudar, e a conferência recusa se mudarem. Depois de autorizada, entregue o cupom novo ao consumidor. No Caixa do programa
para Windows é o botão "Corrigir esta venda"; a nota com o que o Caixa não emite (consumidor com CNPJ ou nome, vale, dados da
autorização do cartão) se corrige por onde foi emitida. A correção e a retomada não enviam ao mesmo tempo: a segunda recebe a
recusa e tenta de novo.

### O que a NFC-e do `rustnf` ainda não faz

* cancelamento por substituição (110112): a biblioteca não o tem;
* inutilização da NFC-e: o `inutNFe` da biblioteca é só do modelo 55;
* prazo de cancelamento de cada UF: o aviso usa o prazo nacional (MOC 7.00, Visao Geral, regra 2P12-14); a lista por UF não
  está nas fontes oficiais que o projeto usa;
* no programa para Windows, a via do estabelecimento do cupom off-line (a camada de aplicação já a gera).

## Agente de IA com confirmação humana

Um agente de IA (um cliente MCP, ou qualquer programa com um token) pode **pedir** a nota ("emita a nota de serviço do cliente Y"),
mas quem **confirma** o efeito fiscal é uma pessoa, por um canal que o token do agente não alcança. O programa não confirma
nada sozinho.

**Três perfis de token**, cada um numa variável de ambiente (nenhum segredo vai no arquivo de configuração; mínimo de 32
caracteres; dois perfis com o mesmo valor: o servidor recusa subir):

| perfil | variável | o que alcança |
|---|---|---|
| `emitir` | `--token-env` | tudo, direto, como sempre foi; mais confirmar e recusar pedidos aguardando e ler o registro (`GET /trilha`) |
| `preparar` | `--token-preparar-env` | o que o `leitura` alcança, mais gravar cadastros; o que tem efeito fiscal (emitir, cancelar, registrar evento, corrigir, inutilizar, retomar pendentes, manifestar) **não executa**: vira um pedido *aguardando a confirmação de uma pessoa*. Exige `[notas].pasta`: sem ela o servidor recusa subir |
| `leitura` | `--token-leitura-env` | consultar, conferir na Sefin/SEFAZ, listar, mostrar, sincronizar as recebidas e acompanhar os pedidos. Nada de gravar cadastro nem de efeito fiscal |

```
$ rustnf serve --permitir-emissao --pfx certificado.pfx --senha-env SENHA_A1 \
    --token-env TOKEN_EMITIR --token-preparar-env TOKEN_AGENTE --token-leitura-env TOKEN_CONSULTA
```

Token ausente ou errado é 401; token válido de perfil que não alcança a rota é **403** (`sem_permissao`, com a frase "este token
só lê; peça a quem administra o token de preparar"). No MCP, `tools/list` mostra só o que o perfil alcança e, no `preparar`, a
descrição das ferramentas de efeito diz que a chamada cria um pedido aguardando. Cada ferramenta e cada rota tem uma **classe**
(`livre`, `leitura`, `cadastro`, `efeito`), escolhida num lugar só por face (`mcp/ferramentas*.rs` e `http/classes.rs`) e coberta
por teste; as ferramentas de cálculo, conferência, montagem, DANFE, NCM e explicação do `cStat` (`livre`) seguem sem token, e `conferir_*`/`montar_*` com
`cliente` ou `servico` por referência exigem um token de qualquer perfil.

**A prévia.** A chamada de efeito com o token de preparar confere o pedido (sem rede e sem gastar número; se a conferência
recusa, volta a recusa e nada é guardado) e devolve, com HTTP 202, a prévia em palavras de quem não é contador:

```
{"estado":"aguardando","mensagem":"aguardando a confirmacao de uma pessoa","id":"3f9a61c2d07b44e8",
 "valido_ate":"2026-12-01T13:00:00Z","acao":"emitir_nfse","ambiente":"producao restrita: teste",
 "documento":"NFS-e (nota fiscal de servico)","emitente":{"nome":"Empresa Ficticia LTDA","documento":"11.***.***/****-81"},
 "cliente":{"nome":"Cliente Teste","documento":"529.***.***-25"},"servico":{"descricao":"Revisao",...},
 "valor_total":"150.00","tributos":{"iss":{...},"ibs_cbs":{...}},"limites":{"ja_saiu_hoje":"R$ 0,00",...}}
```

O pedido fica em `<pasta de notas>/aguardando/<id>.json` com os argumentos **já resolvidos** (mudar o cadastro depois não muda o
pedido), o ambiente, a prévia, quem pediu, os prazos e o estado (`aguardando`, `executando`, `confirmado`, `recusado`,
`expirado`, `falhou`). A validade é `[agente] validade_horas` (padrão 24; de 1 a 168). O número da DPS ou da NF-e e a data de
emissão não ficam guardados: saem na confirmação, como na emissão direta. Se a configuração mudou no meio (emitente, série, regime) e a
nota sairia diferente da prévia, a confirmação é recusada (409) e nada é enviado. O agente acompanha por `listar_aguardando` e
`mostrar_aguardando` (MCP) ou `GET /aguardando` e `GET /aguardando/{id}`; **não existe ferramenta MCP que confirme ou recuse**.

**A pessoa confirma** pela linha de comando, na máquina do servidor, ou pela API HTTP com o token de emitir:

```
$ rustnf aguardando listar
$ rustnf aguardando mostrar 3f9a61c2d07b44e8          # a prévia, em palavras
$ rustnf aguardando confirmar 3f9a61c2d07b44e8 --senha-env SENHA_A1   # executa pelo MESMO caminho da emissão direta, uma vez só
$ rustnf aguardando recusar 3f9a61c2d07b44e8 --motivo "valor errado"
$ rustnf aguardando limpar --antes 30                 # só expirados, recusados, confirmados e falhos antigos
$ curl -X POST -H "Authorization: Bearer $TOKEN_EMITIR" http://127.0.0.1:8080/aguardando/3f9a61c2d07b44e8/confirmar
$ curl -X POST -H "Authorization: Bearer $TOKEN_EMITIR" -d '{"motivo":"valor errado"}' .../aguardando/<id>/recusar
```

**Ou pelo programa para Windows** (tela "Pedidos do assistente"): o programa lê a **mesma pasta de notas** que o servidor e o
`rustnf mcp`, então o que o assistente pede aparece ali, com o número dos que esperam no menu e no Início. Cada pedido mostra a
prévia que o programa montou (quem emite, o cliente com o documento mascarado, o serviço ou os itens, o valor, os tributos, os
avisos de limite), com o ambiente em destaque ("Produção: vale de verdade" ou "Produção restrita: é um teste"). **Confirmar** abre
um diálogo que repete em uma frase o que vai acontecer; **Recusar** pede o motivo, que fica no pedido. Pedido que passa do limite
só sai com uma segunda pergunta ("Confirmar mesmo assim"), e isso vai para o registro. A confirmação pelo programa executa pelo mesmo
caminho da linha de comando e deixa as mesmas linhas no registro, com `face` `janela`. A aba "Registro" lista o mês, da linha mais
nova para a mais antiga.

Confirmar duas vezes, ou em paralelo, deixa passar uma só: o estado `executando` é gravado, com a trava da pasta, antes da
chamada de rede. Pedido expirado, recusado ou já confirmado é recusado em palavras. Se o programa cair no meio (`executando`
há mais de 10 minutos): na NFS-e o pedido pode ser confirmado de novo, porque a Sefin devolve a nota que já existe para o mesmo
número de DPS (a emissão "recupera" a nota); na NF-e e na NFC-e o pedido passa a `falhou` e pede para conferir as pendentes
(`retomar_pendentes_*`) antes de pedir outra nota.

**Limites** (`[limites]` do `rustnf.toml`, todos opcionais; sem a seção, nada muda):

```
[limites]
valor_maximo_nota = "5000,00"   # por nota
valor_maximo_dia = "20000,00"   # soma do dia: NFS-e + NF-e + NFC-e autorizadas; as canceladas CONTAM
notas_maximo_dia = 30
[agente]
validade_horas = 24
```

Valem em todo efeito de emissão que chega por HTTP ou MCP, em qualquer perfil (ao preparar, a recusa vem na hora e diz o número que
estourou; na confirmação o dia é contado de novo, porque outras notas podem ter saído) e na `rustnf aguardando confirmar`, em que a
pessoa pode passar por cima com `--acima-do-limite` (isso vai para o registro). **A emissão direta pela linha de comando
(`rustnf emitir`, `rustnf nfe emitir`...) não tem limite**: é a pessoa no terminal. "Dia" é a data local da máquina, comparada
com a data que o índice da pasta guarda de cada nota (na NF-e e na NFC-e conta também o dia do envio, e a NFS-e sem resposta conta
como a pendente); sem a pasta de notas, `[limites]` recusa subir o servidor.

**O registro de quem pediu o que:** `<pasta de notas>/trilha/AAAA-MM.jsonl`, uma linha JSON por fato, só acrescenta. Cada
efeito e cada gravação de cadastro deixa uma linha `pedido` (gravada ANTES: se não puder ser gravada, a ação não acontece) e uma
`resultado`; criação, confirmação, recusa e expiração de pedido aguardando e toda recusa por perfil ou limite também entram.
Campos: `quando` (UTC), `fase`, `face` (`cli`, `http`, `mcp`, `janela`), `perfil` (o nome, nunca o token), `solicitante` **declarado**
(cabeçalho `X-Rustnf-Solicitante` na HTTP, `clientInfo` do MCP, usuário do sistema na linha de comando: ninguém confere),
`acao`, `alvo` (id do pedido, chave, apelido ou código), `valor`, `resultado` e `codigo`. Nunca entram CPF ou CNPJ inteiro, XML,
senha, token nem endereço. Para ler: `rustnf trilha [--mes AAAA-MM] [--json]` ou `GET /trilha?mes=AAAA-MM` (só o token de emitir).

## API HTTP

```
rustnf serve                                   # 127.0.0.1:8080, so' leitura
rustnf serve --porta 0                         # qualquer porta livre (o endereco sai no stderr)
```

Opções: `--endereco` (padrão `127.0.0.1`), `--porta`, `--limite-corpo` (bytes; padrão 1048576),
`--tempo-limite` (segundos; padrão 60), `--origem-permitida` (repetível), `--folga-relogio`. Ctrl+C, ou o SIGTERM do
`docker stop` e do systemd, para o servidor limpo: ele espera até 180 segundos pela emissão que ainda corre. O `docker stop` só
espera 10 segundos antes de derrubar o programa: dê-lhe 200 (`--stop-timeout 200` no `docker run`, `stop_grace_period: 200s` no Compose e
`TimeoutStopSec=200` no systemd).

| rota | corpo | resposta |
|---|---|---|
| `GET /health` | | `{"status":"ok","versao":"...","emissao":false,"nfe":false,"nfce":false,"nfce_csc_guardado":false}` (`nfe` e `nfce`: a NF-e e a NFC-e podem falar com a SEFAZ neste servidor; `nfce_csc_guardado`: só um booleano, `true` quando o QR Code é o da versão 2 e o CSC foi lido do cofre ao subir) |
| `GET /openapi.json` | | a API inteira descrita em OpenAPI 3.1, para gerar o cliente: rotas, parâmetros, corpo de cada pedido, perfil de token e erros. Sem token. A mesma saída do `rustnf openapi` |
| `POST /calcular` | JSON de `calcular` | JSON da prévia |
| `POST /dps/conferir` | JSON da DPS | `{"ok":true}` ou 422 com o campo |
| `POST /dps/montar` | JSON da DPS | `{"xml":"..."}` |
| `POST /danfse` | XML da NFS-e (`?situacao=cancelada&canhoto=false`) | `application/pdf` |
| `POST /emitir` | JSON da DPS | JSON do resultado (só com emissão) |
| `POST /cancelar` | `{"chave","motivo","justificativa"}` | JSON do resultado (só com emissão) |
| `GET /nfse/{chave}` | | JSON da NFS-e (só com emissão) |
| `GET /dps/{id}` | (`?com_nota=true` busca a nota) | a chave que a DPS gerou (só com emissão) |
| `GET /nfse/{chave}/eventos/{tipo}/{sequencia}` | | o evento, conferido com a chave e o tipo (só com emissão) |
| `POST /eventos` | `{"chave","tipo","motivo","justificativa"}` | JSON do resultado (só com emissão) |
| `GET /notas` | (`?modelo=nfse\|nfe\|nfce`, obrigatório; `&de=`, `&ate=`, `&situacao=`, `&busca=`, `&limite=`, `&pular=` ou `&depois_de=`) | uma página das notas **emitidas** que estão na pasta: `{"modelo","total","pular","faltam","notas":[...]}`, com o documento do cliente mascarado, sem rede (só com emissão) |
| `GET /notas/totais` | (`?mes=AAAA-MM`, `&por=competencia\|emissao`) | quanto a empresa faturou no mês, por modelo e no total, como o `rustnf notas totais --json` (só com emissão) |
| `GET /notas/pacote` | (os mesmos) | `application/zip`: o pacote do mês para o contador, o mesmo do `rustnf notas exportar --zip`; mês sem nota é 404 (só com emissão) |
| `GET /notas/numeros` | (`?modelo=`, `&serie=`) | o próximo número de cada modelo e, na NF-e e na NFC-e, os números pulados em faixas (só com emissão) |
| `GET /certificado` | | de quem é o certificado do servidor, até quando vale e se assina hoje; nunca a chave nem a senha (só com emissão) |
| `POST /notas/atualizar` | filtro: `{"de","ate","situacao","busca","intervalo_ms"}` (todos opcionais) | relatório: `conferidas`, `mudaram`, `iguais`, `falhas` (só com emissão) |
| `POST /recebidas/sincronizar` | `{"lotes"?, "desde"?}` (o corpo é opcional) | JSON da sincronização das NFS-e recebidas: `status`, `frase`, `tipos`, `papeis`, `avisos`, `espera_ate` (só com emissão; **rede**, só lê) |
| `GET /recebidas` | (`?papel=`, `?situacao=`, `?de=`, `?ate=`, `?busca=`) | `{"notas":[...]}` das NFS-e recebidas, sem rede (só com emissão) |
| `GET /recebidas/{chave}` | | a nota, os eventos e o caminho do XML, sem rede (só com emissão) |
| `GET /recebidas/cursor` | | o cursor de cada titular e ambiente, sem rede (só com emissão) |
| `GET /clientes` | (`?busca=`) | `{"clientes":[{apelido, nome, documento mascarado}]}` (só com emissão, **com o Bearer**) |
| `GET /clientes/{apelido}` | | o cliente inteiro; a referência pode ser o apelido, o documento ou parte do nome (só com emissão) |
| `PUT /clientes/{apelido}` | JSON do cliente (`?trocar=true` troca o cadastro inteiro) | `{"ok":true,"cliente":{...}}` (só com emissão) |
| `DELETE /clientes/{apelido}` | | `{"ok":true,"apagado":{...}}`: só o apelido exato (só com emissão) |
| `POST /clientes/importar` | o arquivo, CSV ou JSON (`?formato=csv\|json`, `?substituir=true`) | `{"ok":true,"criados":N,"substituidos":M}`; tudo ou nada (só com emissão) |
| `GET /servicos`, `GET`/`PUT`/`DELETE /servicos/{codigo}`, `POST /servicos/importar` | como os de clientes | o cadastro de serviços (só com emissão) |
| `GET /produtos`, `GET`/`PUT`/`DELETE /produtos/{codigo}`, `POST /produtos/importar` | como os de clientes | o cadastro de produtos da NF-e e da NFC-e (só com emissão) |
| `GET /aguardando`, `GET /aguardando/{id}` | | os pedidos que esperam a confirmação de uma pessoa e a prévia de um (token de qualquer perfil; só com emissão) |
| `POST /aguardando/{id}/confirmar` | | executa o pedido, uma vez só; a resposta é a da emissão direta, mais `aguardando` (**só o token de emitir**; limites conferidos de novo) |
| `POST /aguardando/{id}/recusar` | `{"motivo"}` | recusa o pedido (**só o token de emitir**) |
| `GET /trilha` | (`?mes=AAAA-MM`) | `{"mes","linhas":[...]}`: o registro de quem pediu o que (**só o token de emitir**) |
| `POST /webhooks/stripe` | o aviso do Stripe, com o cabeçalho `Stripe-Signature` | a venda paga vira pedido aguardando, nota ou pendência (sem token: vale a assinatura; só com `[stripe]` e os segredos; veja "Venda paga no Stripe vira NFS-e") |
| `GET /stripe/pendencias` | | `{"pendencias":[{"chave","quando","valor","motivos"}]}`: as vendas pagas que ficaram para a pessoa (token de qualquer perfil) |
| `POST /mcp` | mensagem JSON-RPC | veja abaixo |

Com `--token-preparar-env`, as rotas de efeito fiscal (`/emitir`, `/cancelar`, `/eventos`, `/nfe/emitir`, `/nfe/epec`, `/nfe/cancelar`, `/nfe/corrigir`, `/nfe/entrega/comprovar`, `/nfe/entrega/insucesso`, `/nfe/entrega/cancelar`, `/nfe/inutilizar`, `/nfe/pendentes/retomar`, `/nfe/recebidas/manifestar`, `/nfe/recebidas/baixar` com `"ciencia": true` (sem a flag é leitura), `/nfce/emitir`, `/nfce/cancelar`, `/nfce/pendentes/retomar`) respondem **202** com a prévia e o `id` em vez de executar; veja [Agente de IA com confirmação humana](#agente-de-ia-com-confirmação-humana). Token de leitura recebe 403 nelas. Cabeçalho `X-Rustnf-Solicitante: nome` (opcional) diz quem pede, para o registro.

Nas rotas `/notas`, `/notas/totais`, `/notas/pacote` e `/notas/numeros`, um parâmetro de nome errado ou repetido é recusado (400), para um filtro
ignorado não devolver as notas de todos os clientes como se fossem as pedidas. A lista traz 100 notas por página (`limite`, no máximo 1000) e diz em
`faltam` quantas ficaram para a próxima (`pular`). A lista vai da mais nova para a mais velha: para uma nota
emitida entre duas páginas não repetir nenhuma, peça a seguinte com `depois_de` (a `chave` da última nota que veio) no lugar de `pular`. As faixas de `situacao=inutilizada` não têm chave: nelas só vale `pular`. Sem `mes`, vale o mês de hoje em Brasília. A nota de homologação só entra nos totais e no
pacote do modelo que está configurado em teste, e o corpo diz quantas entraram (`homologacao_dentro`) ou ficaram fora (`homologacao_fora`). O que ficou
incompleto no pacote está no `LEIA-ME.txt` dentro dele.

As rotas `/clientes`, `/servicos` e `/produtos` estão em [Cadastros de clientes, de serviços e de produtos](#cadastros-de-clientes-de-serviços-e-de-produtos), e as `/recebidas`, em [NFS-e recebidas](#nfs-e-recebidas). As rotas da NF-e (`/nfe/...`) estão em [NF-e pela API](#nf-e-pela-api) e as da NFC-e (`/nfce/...`), em [NFC-e pela API](#nfc-e-pela-api).

```
$ curl -s http://127.0.0.1:8080/health
{"emissao":false,"nfce":false,"nfce_csc_guardado":false,"nfe":false,"status":"ok","versao":"0.3.0"}

$ curl -s -X POST http://127.0.0.1:8080/calcular -H 'Content-Type: application/json' \
    --data-binary @crates/rustnf-cli/exemplos/calculo.json

$ curl -s -X POST http://127.0.0.1:8080/dps/montar -H 'Content-Type: application/json' \
    --data-binary @crates/rustnf-cli/exemplos/dps.json

$ curl -s -X POST 'http://127.0.0.1:8080/danfse?situacao=valida' --data-binary @crates/rustnf-cli/exemplos/nfse.xml \
    -o danfse.pdf
```

### Emissão pela API

Para várias empresas num servidor só, veja [Vários emissores no mesmo servidor](#vários-emissores-no-mesmo-servidor).

As rotas `/emitir`, `/cancelar`, `/nfse/{chave}`, `/dps/{id}`, `/nfse/{chave}/eventos/{tipo}/{sequencia}`, `/eventos` e `/notas/atualizar` **nem existem** (404) sem `--permitir-emissao`. Com a opção, o
servidor exige certificado, ambiente e um token: sem token configurado, ele recusa subir.

```
$ export SENHA_A1='...'
$ export TOKEN_RUSTNF="$(head -c 48 /dev/urandom | base64 | tr -d '=+/\n')"      # 32 caracteres no minimo
$ rustnf serve --permitir-emissao --pfx certificado.pfx --senha-env SENHA_A1 \
    --ambiente restrita --token-env TOKEN_RUSTNF

$ curl -s -X POST http://127.0.0.1:8080/emitir -H "Authorization: Bearer $TOKEN_RUSTNF" \
    -H 'Content-Type: application/json' --data-binary @pedido.json
$ curl -s http://127.0.0.1:8080/nfse/<chave> -H "Authorization: Bearer $TOKEN_RUSTNF"
$ curl -s -X POST http://127.0.0.1:8080/cancelar -H "Authorization: Bearer $TOKEN_RUSTNF" \
    -H 'Content-Type: application/json' \
    -d '{"chave":"<chave>","motivo":"1","justificativa":"Valor digitado errado na nota"}'
```

O servidor lê o mesmo arquivo de configuração da linha de comando (`rustnf serve --config rustnf.toml`). No `/emitir`,
o `[emitente]` completa o que o pedido não traz; com `[notas].pasta`, o `numero` da DPS pode faltar (vale o próximo da
série), a nota autorizada é guardada e a resposta traz `guardada` e `numero_dps` (e `aviso` ou `recuperada_difere`,
nos casos descritos em [Pasta de notas](#pasta-de-notas)). No `/cancelar`, o cancelamento registrado marca a nota na
pasta. O servidor emite uma nota por vez, para duas emissões simultâneas não pegarem o mesmo número; o `/eventos` e o `/notas/atualizar` entram na mesma fila, e a atualização consulta uma nota e uma consulta por vez. `POST /eventos` recusa (422) o 101101 e os eventos do fisco antes de qualquer envio. `POST /notas/atualizar` responde 200 com o relatório mesmo havendo `falhas` (quem chama confere a lista); num lote grande ela passa do tempo limite da requisição, e o que foi conferido até lá já está gravado: use o filtro (período, situação) para dividir o trabalho. Sem `[emitente]`
e sem pasta de notas, o pedido precisa vir completo, com o `numero`.

**Chave de idempotência.** Nas emissões (`/emitir`, `/nfe/emitir`, `/nfe/epec`, `/nfce/emitir`), o cabeçalho
`Idempotency-Key: <chave>` (1 a 255 caracteres ASCII visíveis: um UUID, o id da venda) garante que o mesmo pedido repetido
nunca vira segunda nota, mesmo depois de um 504 ou de uma conexão que caiu. **Ao repetir a mesma venda, mande a mesma chave:** outra
chave é outra venda, e pode sair uma segunda nota. Com a primeira chamada ainda no ar, a
repetição recebe 409 (`conflito`); depois dela, a NFS-e sai com o mesmo número de DPS (a Sefin devolve a nota que já
existe) e a NF-e e a NFC-e que já estão na pasta são recusadas (409) com a chave de acesso delas; a nota rejeitada sai da
pasta, e a repetição emite de novo. A NFS-e da primeira chamada que foi cancelada depois não é refeita com a mesma
chave: para emitir de novo, use outra. A mesma chave com outro pedido é recusada (409). Com o perfil `preparar`, a repetição
devolve o mesmo pedido aguardando. Preparar com a chave que já enviou nota, ou emitir com a chave de um pedido à espera ou já
confirmado, dá 409. A nota de homologação não segura a chave em produção. A chave mora em `<pasta de notas>/idempotencia/` (o nome do arquivo é o sha256 da
chave) e precisa da pasta de notas. No MCP é o campo `chave_idempotencia` das ferramentas de emissão; na linha de
comando, `--chave-idempotencia` em `rustnf emitir`, `rustnf nfe emitir`, `rustnf nfe epec` e `rustnf nfce emitir`.

Campo que a DPS não conhece: o `/emitir` recusa o pedido (422, com o campo) antes de qualquer envio; com
`?estrito=false` ele emite sem o campo e a resposta traz a lista em `campos_desconhecidos`. `/dps/conferir` e
`/dps/montar` só devolvem a lista, a menos que a rota leve `?estrito=true`.

Segurança: escuta em `127.0.0.1` por padrão (fora dele o tráfego é HTTP puro: ponha um proxy com TLS na frente); sem
CORS; cabeçalho `Origin` de fora do próprio computador recebe 403; teto de corpo e tempo limite por requisição; token
comparado em tempo constante; o PDF é gerado fora do laço assíncrono. Todo erro tem o envelope único:

```
{"erro": {"codigo": "recusa", "mensagem": "...", "campo": "infDPS/serie"}}
```

Códigos: `entrada_invalida` (400), `nao_autorizado` (401), `nao_encontrada` (404), `conflito` (409), `corpo_grande` (413),
`recusa` (422), `sefin` (502), `tempo_esgotado` (504), `erro_interno` (500). A mensagem nunca traz caminho de arquivo,
senha, token, chave de acesso nem o XML assinado, e nada disso vai para o registro do servidor (stderr).

### Vários emissores no mesmo servidor

`rustnf serve --emissores PASTA` atende várias empresas num processo só. Cada subpasta é um emissor, com a configuração, o
certificado e as notas dele, e o nome dela é o **apelido** no endereço:

```
emissores/
  joao/   rustnf.toml   a1.pfx   notas/
  maria/  rustnf.toml   a1.pfx   notas/
```

```toml
# emissores/joao/rustnf.toml: os caminhos são relativos a esta subpasta
[emitente]
cnpj = "11222333000181"
nome = "OFICINA TESTE"
municipio = "3550308"

[sefin]
ambiente = "restrita"
pfx = "a1.pfx"

[notas]
pasta = "notas"
```

A senha e os tokens vêm do ambiente, com o apelido em maiúsculas e o hífen trocado por `_`:

```
$ export RUSTNF_EMISSOR_JOAO_SENHA='...'  RUSTNF_EMISSOR_JOAO_TOKEN='...'      # token: 32 caracteres no mínimo
$ export RUSTNF_EMISSOR_MARIA_SENHA='...' RUSTNF_EMISSOR_MARIA_TOKEN='...'
$ export TOKEN_ADMIN='...'
$ rustnf serve --permitir-emissao --emissores emissores --token-admin-env TOKEN_ADMIN

$ curl -s -X POST http://127.0.0.1:8080/emissores/joao/emitir -H "Authorization: Bearer $RUSTNF_EMISSOR_JOAO_TOKEN" \
    -H 'Content-Type: application/json' --data-binary @pedido.json
```

* **As rotas são as mesmas**, com `/emissores/{apelido}` na frente, inclusive o MCP (`/emissores/{apelido}/mcp`). Os perfis também:
  `RUSTNF_EMISSOR_<APELIDO>_TOKEN_PREPARAR` e `_TOKEN_LEITURA` são opcionais.
* **Um não vê o outro.** Cada emissor tem a sua numeração, os seus limites e a sua fila. O token de um não abre o outro, e sem o token
  certo a resposta é 404 em toda rota, igual à do apelido que não existe.
* **`GET /emissores`**, com o token de `--token-admin-env`, lista os emissores, a validade de cada certificado e o motivo de quem
  ficou fora do ar. Esse token não emite nem lê nota de ninguém. O `GET /health` da raiz só diz que o servidor está no ar.
* **O defeito de um não derruba os outros.** Arquivo errado, senha que falta ou certificado de outro documento deixam só aquele emissor fora
  do ar, com o motivo no stderr e em `GET /emissores`. O certificado vencido não tira o emissor do ar: as notas dele continuam acessíveis.
* **O que misturaria dois emissores tira os dois do ar:** a mesma pasta de notas, o mesmo CNPJ ou CPF no mesmo ambiente (a numeração sairia
  dobrada; use um emissor só e mande a `serie` no pedido) ou o mesmo token.
* **O pedido emite só em nome do emissor do endereço.** Outro CNPJ ou CPF em `prestador.documento` ou `emit.documento`, ou um `tp_amb` que não é o da
  configuração dele, é recusado (422) antes de gastar número.
* **As variáveis `RUSTNF_*` de um emissor só** (`RUSTNF_PFX`, `RUSTNF_NOTAS_PASTA`, `RUSTNF_SERIE`...) são recusadas, porque passariam por cima do
  arquivo de todos. Valem as do servidor (`RUSTNF_ENDERECO`, `RUSTNF_PORTA`, `RUSTNF_LIMITE_CORPO`, `RUSTNF_TEMPO_LIMITE`,
  `RUSTNF_ORIGENS_PERMITIDAS`) e a `RUSTNF_INICIO_COBRANCA`. O endereço e a porta vêm das opções ou do ambiente, e não do `[servidor]` de um emissor.
* **Para incluir ou trocar um emissor**, mude a pasta e reinicie o servidor.
* **Ainda não tem:** cadastrar emissor pela API e o Stripe (o emissor com `[stripe]` ligado fica fora do ar e diz por quê).

### NF-e pela API

A NF-e (modelo 55) entra no MESMO servidor, com as mesmas regras de segurança e as mesmas funções da camada de aplicação
que `rustnf nfe` usa: nenhuma regra fiscal mora na API. O servidor lê a `[nfe]` e a `[notas].pasta` do arquivo de
configuração; o ambiente da NF-e é o de `[nfe].ambiente` (`homologacao` por padrão) e **não muda com o `--ambiente` da
NFS-e**. O certificado é o mesmo do `--pfx`.

| rota | corpo | resposta | função de `rustnf_app::nfe` |
|---|---|---|---|
| `POST /nfe/conferir` | pedido da NF-e ([docs/NFE_PEDIDO.md](docs/NFE_PEDIDO.md)) | `{"ok":true,"chave","serie","numero","totais","avisos"}` ou 422 com o campo e a rejeição | `montar_pedido` |
| `POST /nfe/montar` | o mesmo pedido | `{"xml","assinada":false,"chave",...}`: monta, **nunca assina**, não envia e não reserva o número | `montar_pedido` |
| `POST /nfe/danfe` | XML da NF-e autorizada, `nfeProc` (`?canhoto=false&cancelada=true`) | `application/pdf` | `danfe_do_xml` |
| `GET /nfe/ncm` | (`?texto=camiseta+algodão`, ou o código `?texto=2203.00.00`; `&data=AAAA-MM-DD`, `&limite=` de 1 a 500, padrão 50) | o mesmo JSON do `rustnf nfe ncm --json`: a busca lista **todos** os NCM que casaram até o limite (o programa nunca escolhe), o código diz se vale na data; sem rede e sem token | `ncm_do_pedido` |
| `GET /nfe/explicar/{cstat}` | (`?motivo=` o `xMotivo`, de onde sai o item) | o mesmo JSON do `rustnf nfe explicar --json`: o que houve e o que fazer; sem rede e sem token | `explicar_json` |
| `POST /nfe/emitir` | o pedido | JSON do resultado (só com emissão) | `emitir` |
| `POST /nfe/epec` | o pedido, com `x_just` ou `[nfe].motivo_contingencia`; e `"substitui": "<chave>"` se a venda tinha uma NF-e sem resposta (a nota fica ligada ao EPEC e a retomada só a consulta) | JSON do resultado, com `substitui` se houve vínculo (só com emissão) | `epec_substituindo` |
| `GET /nfe/{chave}` | | JSON da consulta; atualiza a pasta e guarda nela o evento registrado que faltava (`eventos_guardados`) (só com emissão) | `consultar` |
| `POST /nfe/cancelar` | `{"chave","justificativa","protocolo"?}` | JSON do evento (só com emissão) | `cancelar` |
| `POST /nfe/corrigir` | `{"chave","texto","sequencia"?}` | JSON do evento (só com emissão); se a SEFAZ já tinha uma carta que a pasta não conhece, a `frase` ou o `aviso` diz qual | `corrigir` |
| `POST /nfe/entrega/comprovar` | `{"chave","imagem_base64","documento","nome","entregue_em","latitude"?,"longitude"?,"sequencia"?}` | JSON do evento 110130 (só com emissão); só o hash da imagem vai à SEFAZ | `nfe entrega comprovar` |
| `POST /nfe/entrega/insucesso` | `{"chave","imagem_base64","motivo","justificativa"?,"tentativa"?,"tentativa_em","latitude"?,"longitude"?,"sequencia"?}` | JSON do evento 110192 (só com emissão); `motivo`: `recebedor_nao_encontrado`, `recusa`, `endereco_inexistente` ou `outro` (com justificativa) | `nfe entrega insucesso` |
| `POST /nfe/entrega/cancelar` | `{"chave","tipo","protocolo"?,"sequencia"?}` | JSON do evento 110131 ou 110193 (só com emissão); `tipo`: `comprovante` ou `insucesso` | `nfe entrega cancelar` |
| `POST /nfe/inutilizar` | `{"serie"?,"inicio","fim","justificativa"}` | JSON da inutilização (só com emissão) | `inutilizar` |
| `GET /nfe/status` | (`?svc=true` pergunta a SVC) | estado do serviço (só com emissão) | `status` |
| `GET /nfe/pendentes` | | `{"notas":[...]}` sem rede, com `substituida_por` e `a_fazer` na nota substituída (só com emissão) | `NotasNfe::a_resolver` |
| `POST /nfe/pendentes/retomar` | | `{"notas":[...]}`: consulta a MESMA chave de cada pendente; a substituída por um EPEC só é consultada e volta com `a_fazer` (`cancelar`, `inutilizar`, `consultar`, que é retomar de novo, ou, com dois EPEC para a mesma venda, `falar_com_o_contador`); em AC, BA e SP a que a SEFAZ não tem sai da pasta na segunda retomada, 1 hora depois, com o `status` `numero_pulado`; `epec_sem_nota` é a que tem EPEC registrado e saiu da pasta sem ser transmitida, e `epec_sem_marca`, a que tem EPEC registrado e a pasta não gravou isso: acerte a pasta e retome (só com emissão) | `retomar` |
| `POST /nfe/recebidas/sincronizar` | `{"lotes"?}` (o corpo é opcional) | JSON da sincronização: `status`, `frase`, `documentos`, `tipos`, `cursor` (só com emissão; **rede**) | `sincronizar` |
| `GET /nfe/recebidas` | (`?situacao=`, `?busca=`) | `{"notas":[...]}` das NF-e recebidas, sem rede (só com emissão) | `listar` |
| `GET /nfe/recebidas/cursor` | | o cursor da distribuição, sem rede (só com emissão) | `cursor` |
| `POST /nfe/recebidas/baixar` | `{"chave","ciencia"?}` | JSON da baixa; com `ciencia` registra a ciência da operação, **evento fiscal**: o token de emitir executa e o de preparar cria um pedido aguardando (só com emissão; **rede**) | `baixar` |
| `POST /nfe/recebidas/manifestar` | `{"chave","tipo","justificativa"?}` com `tipo` `ciencia`, `confirmacao`, `desconhecimento` ou `nao_realizada` | JSON do evento: a manifestação é **evento fiscal** (só com emissão; **rede**) | `manifestar` |

`conferir`, `montar` e `danfe` ficam sempre no ar e não usam a rede. As demais (inclusive `/nfe/recebidas`, que também lê a pasta dos documentos recebidos) **nem existem** (404) sem
`--permitir-emissao`, e com ela pedem o `Authorization: Bearer` (401 sem ele). O envelope de erro e os códigos HTTP são os
da NFS-e. O que a SEFAZ não autoriza (rejeição, denegação, sem resposta, serviço parado) volta com o JSON COMPLETO do
resultado (`chave`, `cstat`, `situacao` na pasta) mais o envelope `erro` com a frase e o `cStat`, no status do erro:
422 para recusa de regra e 502 para o que ficou sem resposta (a nota fica `pendente`: use `/nfe/pendentes/retomar`, nunca emita outra no lugar). Campo que o leiaute não conhece
recusa o pedido (422, com o campo) antes de qualquer envio; `?estrito=false` o ignora e a resposta o lista em
`campos_desconhecidos`. O servidor emite, reserva faixa e retoma uma operação por vez, para duas emissões
simultâneas na mesma série não gastarem o mesmo número. Sem `[nfe].uf`, as rotas de efeito fiscal respondem 400 dizendo o que configurar, e
`conferir`, `montar` e `danfe` seguem no ar.

```
$ curl -s http://127.0.0.1:8080/nfe/status -H "Authorization: Bearer $TOKEN_RUSTNF"
$ curl -s -X POST http://127.0.0.1:8080/nfe/emitir -H "Authorization: Bearer $TOKEN_RUSTNF" \
    -H 'Content-Type: application/json' --data-binary @pedido-nfe.json
$ curl -s -X POST http://127.0.0.1:8080/nfe/cancelar -H "Authorization: Bearer $TOKEN_RUSTNF" \
    -H 'Content-Type: application/json' \
    -d '{"chave":"<chave>","justificativa":"Cancelamento por erro de digitacao"}'
$ curl -s -X POST 'http://127.0.0.1:8080/nfe/danfe?canhoto=false' --data-binary @nfe-autorizada.xml -o danfe.pdf
```

O pedido (`pedido-nfe.json`) é o de `rustnf nfe emitir`, com dados fictícios, por exemplo: `{"nat_op":"VENDA","dest":{"documento":"52998224725",
"nome":"CLIENTE TESTE","ind_ie_dest":9,"endereco":{...}},"ind_final":1,"ind_pres":1,"itens":[{"codigo":"1",
"descricao":"Cafe torrado 500g","ncm":"09012100","cfop":"5102","unidade":"UN","quantidade":"2","valor_unitario":"15.90",
"icms":{"codigo":"102"},"pis":{"cst":"49"},"cofins":{"cst":"49"}}],"pagamentos":[{"t_pag":"01","valor":"31.80"}]}`.

### NFC-e pela API

A NFC-e (modelo 65) entra no MESMO servidor, com as mesmas regras de segurança da NF-e, e chama as MESMAS funções da camada de
aplicação que `rustnf nfce` chama: nenhuma regra fiscal mora na API. O servidor lê a `[nfce]` do mesmo arquivo de configuração
(o ambiente e a série dela são os da NFC-e e **não mudam com o `[nfe]` nem com o `--ambiente`**), o `[emitente]` e o `[nfe]`
compartilhados, o mesmo certificado do `--pfx` e a pasta `nfce/` dentro de `[notas].pasta` (numeração própria: uma NFC-e e uma NF-e
na mesma série numeram cada uma a sua, ao mesmo tempo, sem se atrapalhar).

| rota | corpo | resposta | função de `rustnf_app` |
|---|---|---|---|
| `POST /nfce/danfce` | XML da NFC-e, `nfeProc` ou NFe de contingência off-line (`?formato=pdf` ou `escpos`, `largura=80` ou `58`, `colunas=48`, `42` ou `32`, `resumido=true`, `via_estabelecimento=true`, `tributos_por_item=true` ou `false`, `cancelada=true`) | `application/pdf`, ou `application/octet-stream` com `formato=escpos` | `nfce::danfce::{opcoes, pdf, escpos}` |
| `POST /nfce/emitir` | o pedido ([docs/NFE_PEDIDO.md](docs/NFE_PEDIDO.md); o modelo 65 vem sozinho), com `offline` ou `offline_se_necessario` (booleanos, opcionais) | JSON do resultado (só com emissão) | `nfce::emitir` |
| `GET /nfce/{chave}` | | JSON da consulta; atualiza a pasta (só com emissão) | `nfe::consultar` |
| `POST /nfce/cancelar` | `{"chave","justificativa","protocolo"?}` | JSON do evento, com `aviso_prazo` se as 24 horas já acabaram (só com emissão) | `nfce::aviso_de_prazo` e `nfe::cancelar` |
| `GET /nfce/status` | | estado do serviço da NFC-e da UF (só com emissão) | `status_nfce` |
| `GET /nfce/pendentes` | | `{"notas":[...],"pode_fechar_caixa","aviso"}`, sem rede (só com emissão) | `nfce::listar_pendentes` |
| `POST /nfce/pendentes/retomar` | | `{"retomadas":[...],"notas":[o que sobrou],"pode_fechar_caixa","aviso"}`: consulta a MESMA chave de cada pendente e transmite as off-line (só com emissão) | `nfe::retomar` |

`/nfce/danfce` fica sempre no ar e não usa a rede (ele não lê a pasta: o corpo é o XML). Quando os preços saem sem o IBS, a CBS
e o IS que o `vNFTot` soma, porque a nota não deixa calculá-los, a resposta traz o cabeçalho `X-RustNF-Aviso` com o motivo; o
`/nfe/danfe` faz o mesmo. As demais **nem existem**
(404) sem `--permitir-emissao`, e com ela pedem o `Authorization: Bearer` (401 sem ele). `pode_fechar_caixa` é `true` quando não
há NFC-e pendente: faz, na API, o papel do código de saída 4 do `--fechar-caixa`. A NFC-e que a SEFAZ não autoriza volta com o JSON
COMPLETO e o envelope `erro`, como na NF-e (422 para recusa de regra, 502 para sem resposta: a nota fica `pendente` com a chave
no corpo, e se retoma, nunca se emite outra no lugar); a NFC-e off-line volta 200 com `"status":"offline_pendente"` e o `prazo` para
transmitir. O servidor emite uma NFC-e por vez (fila própria). Campo que o leiaute não conhece recusa o pedido (422) antes de qualquer
envio.

**O CSC só se guarda pela linha de comando**, na máquina do servidor (`rustnf nfce csc guardar`). Nenhuma rota nem ferramenta
grava, lê ou apaga o CSC; o servidor o lê do cofre UMA vez, ao subir, para o QR Code versão 2 (guardou depois? reinicie o servidor).
Pedido com um campo de CSC (`csc`, `id_csc`, `idCSC`...) é recusado (422) antes de qualquer envio, **mesmo com `?estrito=false`**, e
o valor nunca aparece em resposta nem em arquivo da pasta de notas (há teste para isso). Sem `[nfce]` utilizável (falta a `[nfe].uf`
compartilhada, ou o QR Code versão 2 sem CSC guardado) as rotas de efeito fiscal da NFC-e respondem 400 dizendo o que fazer; o
`/nfce/danfce`, a NF-e e a NFS-e seguem no ar. Não há `/nfce/conferir` nem `/nfce/montar`: o pedido da NFC-e se confere e se monta
dentro de `/nfce/emitir`, antes de qualquer envio (o `/nfe/conferir` e o `/nfe/montar` seguem sendo do modelo 55).

```
$ curl -s http://127.0.0.1:8080/nfce/status -H "Authorization: Bearer $TOKEN_RUSTNF"
$ curl -s -X POST http://127.0.0.1:8080/nfce/emitir -H "Authorization: Bearer $TOKEN_RUSTNF" \
    -H 'Content-Type: application/json' --data-binary @pedido-nfce.json
$ curl -s http://127.0.0.1:8080/nfce/pendentes -H "Authorization: Bearer $TOKEN_RUSTNF"
$ curl -s -X POST 'http://127.0.0.1:8080/nfce/danfce?formato=escpos&largura=58&colunas=32' \
    --data-binary @nfce-autorizada.xml -o cupom.bin
```

O pedido (`pedido-nfce.json`) é o de `rustnf nfce emitir`, com dados fictícios: `{"nat_op":"VENDA","ind_final":1,"ind_pres":1,
"itens":[{"codigo":"1","descricao":"Cafe torrado 500g","ncm":"09012100","cfop":"5102","unidade":"UN","quantidade":"2",
"valor_unitario":"15.90","icms":{"codigo":"102"},"pis":{"cst":"49"},"cofins":{"cst":"49"}}],"pagamentos":[{"t_pag":"01",
"valor":"31.80"}]}`; para emitir sem internet, acrescente `"offline":true`.

### Venda paga no Stripe vira NFS-e

Com `[stripe]` na configuração e os dois segredos do Stripe, o servidor recebe o aviso de pagamento do Stripe (o
webhook) em `POST /webhooks/stripe` e transforma a venda paga no Checkout em pedido de NFS-e. Por padrão o pedido espera
a confirmação de uma pessoa, como o de um agente de IA (`rustnf aguardando confirmar`, `POST /aguardando/{id}/confirmar`
ou o programa para Windows); com `modo = "emitir"` a nota sai na hora, dentro dos `[limites]`.

```toml
[stripe]
modo = "aguardar"               # ou "emitir"
servico_padrao = "consultoria"  # o codigo do cadastro de servicos quando o Stripe nao diz

[stripe.base.valores.total]     # o que todo pedido leva alem do pagamento (aqui, o percentual do Simples)
percentual_sn = "4.50"
```

Os dois segredos ficam no cofre do sistema, como a senha do certificado (nunca no arquivo nem na tela):

```
$ echo whsec_... | rustnf stripe guardar webhook    # o segredo do endpoint do webhook; ou --valor-env MINHA_VARIAVEL
$ echo rk_...    | rustnf stripe guardar chave      # a chave restrita
$ rustnf stripe testar                              # diz o que está guardado (nunca o valor) e confere a chave no Stripe
$ rustnf serve --permitir-emissao --token-env TOKEN_EMITIR
```

No servidor sem cofre, cada um vem de uma variável de ambiente, que vence o cofre:
`--stripe-segredo-env STRIPE_WEBHOOK --stripe-chave-env STRIPE_CHAVE`. Com `[stripe]` ligado e um dos dois faltando, o
servidor não sobe e diz qual falta. `rustnf stripe apagar webhook|chave` tira do cofre.

No programa para Windows, **Configurações, Stripe** faz o mesmo sem a linha de comando: o modo (desligada, aguardar a
confirmação ou emitir na hora), o serviço padrão e o campo do CPF/CNPJ no Checkout (gravam no arquivo pelo Salvar); os
dois segredos em campos de senha que só dizem "guardado" ou "não guardado"; e "Testar a chave no Stripe". Quem recebe o
aviso continua sendo o `rustnf serve`, no mesmo computador e com o mesmo usuário do Windows (o cofre é dele).

* **No Stripe:** crie o endpoint do webhook apontando para `https://<seu endereço>/webhooks/stripe` com os eventos
  `checkout.session.completed` e `checkout.session.async_payment_succeeded`, e guarde o segredo do endpoint
  (`whsec_...`). Crie também uma **chave restrita** (`rk_...`) só com leitura de Checkout Sessions e de Products; a chave
  secreta inteira (`sk_...`) é recusada. A chave e o endpoint são da mesma conta e do mesmo modo: chave de teste com a
  NFS-e em produção (ou de produção com a produção restrita) não quebra nada, mas nenhuma venda vira nota sozinha, e o
  `rustnf serve` e o `rustnf stripe testar` avisam. O servidor escuta em `127.0.0.1`: para o Stripe chegar até ele,
  ponha na frente um proxy com HTTPS ou um túnel.
* **No Checkout:** crie o campo `cpfcnpj` (campo personalizado, obrigatório) para o CPF ou o CNPJ de quem compra: a
  coleta de documento do próprio Stripe não cobre o Brasil. Ligue a coleta do endereço de cobrança, que traz o nome.
  Em cada preço (ou produto), o metadata `rustnf_servico` diz o código do serviço no cadastro; sem ele, vale o
  `servico_padrao`.
* **A nota:** o tomador sai do CPF/CNPJ (conferido pelo dígito), do nome e do e-mail do pagamento; o serviço, do cadastro;
  o valor é o que o cliente pagou, depois do cupom (a taxa do Stripe não entra). Só a venda **paga** gera nota: o
  boleto espera o aviso do pagamento. O aviso é conferido pela assinatura e repetido pelo Stripe sem virar segunda nota
  (a chave de idempotência é a da sessão).
* **O que fica para você:** dado que falta ou não confere (sem CPF/CNPJ, serviço fora do cadastro, compra em outra
  moeda, com frete ou com serviços diferentes) vira uma **pendência** em `<pasta>/stripe/pendencias/`, com o valor e os
  motivos: `GET /stripe/pendencias`, `rustnf stripe pendencias` ou a aba **Vendas do Stripe** da tela Pedidos. Corrigida a
  venda (ou o cadastro), o aviso repetido pelo Stripe a resolve; ou emita pela tela e tire a venda da lista com
  `rustnf stripe pendencias --resolver stripe-<id da sessão>` ou o botão "Já resolvi" (fica no registro quem resolveu).
  O pagamento de **teste** do Stripe nunca vira nota de produção.
* **Ainda não conferida contra uma conta do Stripe**, nem no modo teste: os testes usam avisos e respostas montados pela
  documentação do Stripe. Comece pelo modo `aguardar` e com a chave de teste.

## MCP

`POST /mcp` no mesmo servidor, transporte **Streamable HTTP** com resposta JSON (sem SSE) e sem estado. Implementa a
revisão **2026-07-28** da especificação
(<https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http>): cada requisição leva
a versão e as capacidades em `_meta` e os cabeçalhos `MCP-Protocol-Version`, `Mcp-Method` e `Mcp-Name`; também atende
`initialize` da revisão 2025-11-25 para clientes mais antigos. Ferramentas:

| ferramenta | o que faz |
|---|---|
| `calcular_cbs_ibs` | prévia do IBS/CBS (mesmo JSON de `calcular`) |
| `conferir_dps` | confere a DPS; recusa volta com `isError: true` |
| `montar_dps` | XML da DPS |
| `gerar_danfse` | PDF em base64, num recurso embutido |
| `emitir_nfse` | emite como o `POST /emitir`; só com `--permitir-emissao` e o Bearer |
| `consultar_nfse` | consulta pela chave de acesso; só com `--permitir-emissao` e o Bearer |
| `cancelar_nfse` | cancela como o `POST /cancelar`; só com `--permitir-emissao` e o Bearer |
| `consultar_dps` | a chave que a DPS gerou, pelo Id ou pelo número (o emitente da configuração do servidor dá o resto); só com `--permitir-emissao` e o Bearer |
| `consultar_evento` | consulta um evento pela chave, o tipo e a sequência; só com `--permitir-emissao` e o Bearer |
| `registrar_evento` | registra um evento que o contribuinte pede, como o `POST /eventos` (**efeito fiscal**, como `cancelar_nfse`); só com `--permitir-emissao` e o Bearer |
| `sincronizar_nfse_recebidas` | baixa as NFS-e recebidas do ADN e grava na pasta, como o `POST /recebidas/sincronizar`; **só lê**; respeita a espera de uma hora; só com `--permitir-emissao` e o Bearer |
| `listar_nfse_recebidas` | lista as NFS-e recebidas da pasta (`papel`, `situacao`, `de`, `ate`, `busca`); **não usa a rede**, mas lê notas da empresa e por isso também exige `--permitir-emissao` e o Bearer |
| `mostrar_nfse_recebida` | uma NFS-e recebida pela chave, com os eventos e o caminho do XML; não usa a rede; só com `--permitir-emissao` e o Bearer |
| `listar_clientes` / `mostrar_cliente` / `gravar_cliente` / `apagar_cliente` / `importar_clientes` | o cadastro de clientes (`gravar_cliente` aceita `trocar: true`; `importar_clientes` recebe o conteúdo do CSV ou do JSON em `dados` e é tudo ou nada); **nenhuma emite nota**; só com `--permitir-emissao` e o Bearer |
| `listar_servicos` / `mostrar_servico` / `gravar_servico` / `apagar_servico` / `importar_servicos` | o cadastro de serviços, do mesmo jeito; só com `--permitir-emissao` e o Bearer |
| `listar_produtos` / `mostrar_produto` / `gravar_produto` / `apagar_produto` / `importar_produtos` | o cadastro de produtos da NF-e e da NFC-e, do mesmo jeito; só com `--permitir-emissao` e o Bearer |
| `listar_notas` | as notas emitidas da pasta, como o `GET /notas`; só com `--permitir-emissao` e o Bearer |
| `totais_do_mes` | quanto a empresa faturou no mês, como o `GET /notas/totais`; só com `--permitir-emissao` e o Bearer |
| `pacote_do_mes` | grava em `<pasta de notas>/pacotes/notas-AAAA-MM.zip`, no computador do servidor, o pacote para o contador e devolve o caminho, os totais e os avisos; não envia nada a ninguém; só com `--permitir-emissao` e o Bearer |
| `numeros_das_notas` | o próximo número de cada modelo e os pulados, como o `GET /notas/numeros`; só com `--permitir-emissao` e o Bearer |
| `mostrar_certificado` | o titular e a validade do certificado do servidor, como o `GET /certificado`; só com `--permitir-emissao` e o Bearer |
| `atualizar_situacoes` | confere a situação das notas da pasta, como o `POST /notas/atualizar`; só com `--permitir-emissao` e o Bearer |
| `listar_aguardando` / `mostrar_aguardando` | acompanham os pedidos que esperam a confirmação de uma pessoa (estado, prévia, resultado, motivo da recusa); **não há ferramenta que confirme ou recuse**; qualquer perfil |
| `conferir_nfe` | confere o pedido da NF-e (regras do MOC e das NT), sem rede e sem gastar número; recusa volta com `isError: true` |
| `montar_nfe` | XML da NF-e, **nunca assinado** |
| `gerar_danfe` | PDF do DANFE em base64, num recurso embutido |
| `buscar_ncm` | procura o NCM pela descrição ou confere um código, como o `GET /nfe/ncm`; devolve todas as opções até o `limite` e o agente deve deixar a pessoa escolher; sem rede |
| `explicar_retorno_nfe` | explica um `cStat` da SEFAZ (com o `xMotivo`, o item), como o `GET /nfe/explicar/{cstat}`; sem rede |
| `emitir_nfe` | emite como o `POST /nfe/emitir` (**efeito fiscal**); só com `--permitir-emissao` e o Bearer |
| `consultar_nfe` | consulta pela chave e atualiza a pasta; só com `--permitir-emissao` e o Bearer |
| `cancelar_nfe` | cancela como o `POST /nfe/cancelar` (**efeito fiscal**); só com `--permitir-emissao` e o Bearer |
| `corrigir_nfe` | carta de correção, como o `POST /nfe/corrigir` (**efeito fiscal**); só com `--permitir-emissao` e o Bearer |
| `comprovar_entrega_nfe` | comprovante de entrega, como o `POST /nfe/entrega/comprovar` (**efeito fiscal**); só com `--permitir-emissao` e o Bearer |
| `registrar_insucesso_nfe` | insucesso na entrega, como o `POST /nfe/entrega/insucesso` (**efeito fiscal**); só com `--permitir-emissao` e o Bearer |
| `cancelar_entrega_nfe` | cancela o comprovante ou o insucesso, como o `POST /nfe/entrega/cancelar` (**efeito fiscal**); só com `--permitir-emissao` e o Bearer |
| `inutilizar_nfe` | inutiliza uma faixa de números (**efeito fiscal**); só com `--permitir-emissao` e o Bearer |
| `status_sefaz` | estado do serviço da SEFAZ da UF (ou da SVC); só com `--permitir-emissao` e o Bearer |
| `registrar_epec` | emite em contingência EPEC (**efeito fiscal**); `substitui` (a chave da NF-e sem resposta cuja venda o EPEC registra) liga as duas notas; só com `--permitir-emissao` e o Bearer |
| `retomar_pendentes_nfe` | consulta a MESMA chave de cada NF-e pendente (**efeito fiscal**); só com `--permitir-emissao` e o Bearer |
| `sincronizar_recebidas` | baixa os documentos recebidos (distribuição de DF-e) e grava na pasta; respeita a espera de uma hora e o bloqueio 656; só com `--permitir-emissao` e o Bearer |
| `listar_recebidas` | lista as NF-e recebidas da pasta (`situacao`, `busca`); **não usa a rede**, mas lê os documentos da empresa e por isso também exige `--permitir-emissao` e o Bearer |
| `baixar_recebida` | baixa a NF-e de uma chave. Sem `ciencia` só lê (qualquer perfil). **Com `ciencia: true` registra a ciência da operação (evento 210210, efeito fiscal)**: o token de emitir executa, o de preparar cria um pedido aguardando a confirmação de uma pessoa (ação `baixar_recebida_com_ciencia`) e o de leitura recebe 403; só com `--permitir-emissao` e o Bearer |
| `gerar_danfce` | o DANFC-e da NFC-e em PDF de bobina ou, com `formato: "escpos"`, em bytes ESC/POS, em base64 num recurso embutido; não usa a rede nem fala com impressora |
| `emitir_nfce` | emite como o `POST /nfce/emitir` (**efeito fiscal**), com `offline` e `offline_se_necessario`; só com `--permitir-emissao` e o Bearer |
| `consultar_nfce` | consulta pela chave e atualiza a pasta; só com `--permitir-emissao` e o Bearer |
| `cancelar_nfce` | cancela como o `POST /nfce/cancelar` (**efeito fiscal**), com `aviso_prazo`; só com `--permitir-emissao` e o Bearer |
| `status_sefaz_nfce` | estado do serviço da NFC-e da UF (a NFC-e não tem SVC, por isso não é o `status_sefaz`); só com `--permitir-emissao` e o Bearer |
| `pendentes_nfce` | lista, sem rede, as NFC-e pendentes com o prazo, `pode_fechar_caixa` e o aviso; só com `--permitir-emissao` e o Bearer |
| `retomar_pendentes_nfce` | consulta a MESMA chave de cada NFC-e pendente e transmite as off-line (**efeito fiscal**); só com `--permitir-emissao` e o Bearer |
| `manifestar_recebida` | manifestação do destinatário: ciência, confirmação, desconhecimento ou operação não realizada (**efeito fiscal**, assinado com o certificado; não há como desfazer); só com `--permitir-emissao` e o Bearer |

**Perfis.** Cada ferramenta tem uma classe e cada token um perfil (`leitura`, `preparar`, `emitir`): `tools/list` mostra só o que o perfil alcança, e a chamada fora do perfil volta com HTTP 403 em palavras. Com o token de **preparar**, as ferramentas de efeito fiscal (`emitir_nfse`, `emitir_nfe`, `emitir_nfce`, `registrar_epec`, `cancelar_*`, `registrar_evento`, `corrigir_nfe`, `comprovar_entrega_nfe`, `registrar_insucesso_nfe`, `cancelar_entrega_nfe`, `inutilizar_nfe`, `retomar_pendentes_*`, `manifestar_recebida`) **não executam**: devolvem a prévia, o `id` e a frase "aguardando a confirmacao de uma pessoa" (veja [Agente de IA com confirmação humana](#agente-de-ia-com-confirmação-humana)). O `clientInfo` do `_meta` (ou o cabeçalho `X-Rustnf-Solicitante`) vai para o registro como solicitante declarado.

**Marcas de leitura e de efeito.** Cada ferramenta leva `annotations`, para o cliente saber quando pedir confirmação à pessoa: `readOnlyHint` (só
calcula, lê a pasta ou consulta sem gravar), `destructiveHint` (tem efeito fiscal, ou troca e apaga cadastro), `idempotentHint` e `openWorldHint` (fala
com a Sefin ou a SEFAZ). Elas seguem o perfil do token: no `preparar`, a ferramenta de emissão não é marcada como destrutiva, porque só cria um pedido que espera
uma pessoa. A especificação trata as marcas como dicas: quem barra é o perfil do token, no servidor.

**O fluxo do agente.** Para emitir "a nota de serviço do cliente Y, serviço Z, valor V": (1) procure o cliente com
`listar_clientes` (a busca aceita parte do nome ou o documento) e, se faltar, cadastre-o com `gravar_cliente`; (2) o mesmo para o
serviço, com `listar_servicos` e `gravar_servico`; (3) confira com `conferir_dps` passando `"cliente": "<apelido>"`,
`"servico": "<codigo>"` e o `valores` (ou o valor padrão do cadastro), que devolve `cliente` e `servico` com o que o programa
completou; (4) só então emita com `emitir_nfse` (na NF-e e na NFC-e, `conferir_nfe` e `emitir_nfe`/`emitir_nfce` com
`"cliente"` e, em cada item, `"produto"`: `listar_produtos` e `gravar_produto` cuidam do cadastro). Se a referência casar com mais de um cadastro, a ferramenta devolve `isError: true` com a lista dos candidatos
(apelido, nome e documento mascarado): repita com o apelido exato. O programa nunca escolhe entre dois cadastros parecidos.
As instruções do `initialize` e do `server/discover` dizem isso ao agente, conforme o perfil do token (no `preparar`: mostre a prévia à pessoa, diga que ela confirma pelo programa, acompanhe por `mostrar_aguardando` e nunca tente confirmar). `conferir_dps` e `montar_dps` com `cliente` ou
`servico` por referência só passam com o servidor iniciado com emissão e o Bearer, porque o cadastro tem dados de pessoas.

Recusa de regra fiscal volta como resultado da ferramenta com `isError: true`, não como erro de protocolo. Campo que
a DPS não conhece volta listado em `campos_desconhecidos` no `conferir_dps`, e no `emitir_nfse` recusa o pedido
(`isError: true`) antes de qualquer envio. Na NF-e, o pedido com campo desconhecido é sempre recusado (`isError: true`) antes de qualquer envio. A NFC-e também recusa o pedido com campo desconhecido ou de CSC (o CSC só se guarda pela linha de comando; nenhuma ferramenta o recebe). Sem o
Bearer, `tools/list` mostra só as dez de leitura (quatro da NFS-e, `conferir_nfe`, `montar_nfe`, `gerar_danfe`, `buscar_ncm`, `explicar_retorno_nfe` e `gerar_danfce`). Cada ferramenta tem `inputSchema` (JSON Schema). Exemplo:

```
$ curl -s -X POST http://127.0.0.1:8080/mcp \
    -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
    -H 'MCP-Protocol-Version: 2026-07-28' -H 'Mcp-Method: tools/call' -H 'Mcp-Name: conferir_dps' \
    -d '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
          "name":"conferir_dps","arguments":{...a DPS...},
          "_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28",
                   "io.modelcontextprotocol/clientCapabilities":{}}}}'
```

Fora do que foi implementado: respostas em fluxo (SSE) e `subscriptions/listen`, `GET`/`DELETE` no endpoint (405),
recursos, modelos de mensagem, logging, tarefas e autorização OAuth (as ferramentas de emissão usam o Bearer fixo do operador).

### Cliente de desktop (stdio)

Os aplicativos de IA de computador (os "clientes MCP de desktop") abrem o servidor como um processo seu e falam por
`stdin` e `stdout`. É o `rustnf mcp`: o mesmo conjunto de ferramentas do `POST /mcp`, uma mensagem JSON-RPC por linha
(<https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio>), o registro em `stderr` e o fim do `stdin`
encerrando o processo. Serve as duas revisões no mesmo processo: o cliente que manda `_meta` com a versão em cada mensagem
fala a **2026-07-28**; o que abre com `initialize` fala a **2025-11-25**. Como não há cabeçalhos, o `_meta` é a única fonte.

Configuração de exemplo, no formato que esses aplicativos usam (`command`, `args`, `env`). O certificado, o ambiente e a
pasta de notas vêm do arquivo de configuração (veja [Configuração](#configuração)) e a senha do certificado, do cofre do
sistema (`rustnf senha guardar`), então o arquivo do aplicativo não leva segredo nenhum:

```json
{
  "mcpServers": {
    "rustnf": {
      "command": "rustnf",
      "args": ["--config", "/caminho/para/rustnf.toml", "mcp", "--permitir-emissao"],
      "env": {}
    }
  }
}
```

**Perfis no stdio.** Não há Bearer: quem abre o processo é o aplicativo da pessoa, e o que se limita é o **agente** que ele
hospeda. Por isso o perfil vem da linha de comando:

| como se abre | o que o agente alcança |
|---|---|
| `rustnf mcp` | só as ferramentas livres (calcular, conferir, montar, gerar o DANFSe e o DANFE, procurar o NCM e explicar o `cStat`), como o servidor HTTP sem token |
| `rustnf mcp --permitir-emissao` | perfil **`preparar`** (o padrão): lê, grava cadastro, e o que tem efeito fiscal vira um pedido aguardando que a pessoa confirma por `rustnf aguardando confirmar`; exige a pasta de notas |
| `... --perfil leitura` | só consulta, confere e lista |
| `... --perfil emitir` | emite e cancela **sem confirmação**, dentro dos `[limites]`: o agente tem o mesmo poder da pessoa; só vale quando a pessoa o escreve |

Confirmar, recusar e ler o registro continuam fora do MCP em qualquer perfil e transporte. `--token-env` não existe no
`rustnf mcp` (recusa com a explicação) e a senha do certificado não pode vir de `--senha-stdin`, porque o `stdin` é do
protocolo (use o cofre ou `--senha-env`). O registro de quem pediu o que ganhou o campo `transporte` (`http` ou `stdio`)
nas linhas do MCP, e o solicitante declarado vem do `clientInfo` do `initialize` ou do `_meta` da mensagem.

**Clientes testados.** Cada cliente abaixo listou as ferramentas e chamou uma ferramenta livre (`calcular_cbs_ibs`), uma de
leitura (`listar_clientes`, com pasta de ensaio) e, no perfil `preparar`, `emitir_nfse` (devolveu a prévia e o `id`, sem
enviar nada: o emissor ficou sem rede):

| cliente | versão | transporte | revisão negociada | resultado |
|---|---|---|---|---|
| MCP Inspector (modo CLI) | 2.17.0 | stdio | 2025-11-25 | funcionou |
| MCP Inspector (modo CLI) | 2.17.0 | Streamable HTTP | 2025-11-25 | funcionou |
| SDK oficial de Python (`mcp`) | 2.3.0 | stdio | 2026-07-28 (modo automático) e 2025-11-25 (`initialize`) | funcionou |
| SDK oficial de Python (`mcp`) | 2.3.0 | Streamable HTTP | 2026-07-28 (modo automático) e 2025-11-25 (`initialize`) | funcionou |
| SDK oficial de Python (`mcp`) | 1.30.0 | stdio e Streamable HTTP | 2025-11-25 | funcionou |

Nenhum aplicativo de desktop (os que trazem o cliente MCP embutido) foi testado: os clientes acima são os de linha de
comando e os SDKs.

## Programa para Windows

`rustnf-gui` é o programa com telas, para usar o rustnf sem editar o arquivo TOML. **Só existe para Windows** nesta versão
(o GPUI também tem Linux e macOS, mas o `rustnf-gui` só é construído e conferido para Windows); em outro sistema o executável avisa e sai com código 2. Ele lê e grava o **mesmo
arquivo de configuração** da linha de comando (`--config <arquivo>`, depois `RUSTNF_CONFIG`, depois o local padrão) e
guarda a senha do certificado no Gerenciador de Credenciais do Windows, nunca no arquivo. Aceita só `--config`,
`--version` e `--help`; `RUSTNF_COFRE=desligado` desliga o cofre (o programa avisa que a senha não será guardada).

O que já faz: primeiro uso em três passos (emitente, certificado, pasta das notas); Início com o resumo; Configurações
(emitente, Sefin Nacional com ambiente, certificado, senha, assinatura, tempo limite e folga do relógio, notas, canhoto do
DANFSe, a venda paga no Stripe, alíquotas por ano e tema); botões "Testar certificado" (abre o `.pfx`, sem rede) e "Testar conexão com a Sefin"
(chamada real à Sefin Nacional, só quando você clica); selo fixo do ambiente (Produção ou Produção restrita) e estado
do certificado no rodapé; a **Nova nota**, as **Notas** (com a conferência na Sefin, o histórico e os eventos), a **Consulta** e a **Prévia** (abaixo); e os **Pedidos do assistente**, onde a pessoa confirma ou recusa o que um agente de IA preparou (a seção "Pedidos do assistente", abaixo). O que ainda **não** faz:
os casos de emissão fora do caso comum (veja o fim da Nova nota), que seguem pela linha de comando. Nas Configurações,
Ctrl+S salva e Ctrl+Shift+D descarta o que foi alterado e ainda não foi salvo.

### Nova nota

Item "Nova nota" da barra lateral (Ctrl+N; o Início tem o botão "Emitir uma nota"). Com a configuração incompleta ela só
explica o que falta. O prestador, a série, o município emissor e o regime vêm do `[emitente]`; o número da DPS vem da pasta
de notas e a data e hora de emissão são automáticas. O formulário cobre o **caso comum**, em uma página:

* **tomador** (CNPJ ou CPF com conferência dos dígitos, endereço nacional, com "Buscar endereço pelo CEP": só no
  clique, o CEP vai ao ViaCEP ou à BrasilAPI; ou "nota sem tomador identificado");
* **serviço**: busca na Lista Nacional por texto ou por código, descrição, município da prestação, NBS e códigos opcionais;
* **valores**: valor do serviço, descontos e competência (dinheiro no formato `1.234,56`);
* **ISS**: tributável no município ou não incidência, retenção pelo tomador, alíquota (a padrão do `[emitente]` aparece
  como dica; o resumo mostra o ISS estimado) e os tributos aproximados que o regime do emitente pede (percentual do
  Simples Nacional, ou totais por esfera);
* **tributos federais** (opcional): IRRF, CSLL, contribuição previdenciária e PIS/COFINS;
* **IBS/CBS**: `cIndOp`, `cClassTrib` (o CST sai dele) e consumidor final, com a **sugestão da correlação do Anexo VIII**
  (NBS, `cIndOp` e `cClassTrib`): ela só propõe, só preenche campo vazio e não escolhe calada quando há mais de uma
  classificação. A biblioteca aceita a nota sem este grupo, então a tela o deixa desligável: a nota nasce com ele
  ligado para quem não é optante do Simples Nacional e desligado para o optante.

**Tomador já usado.** Ao digitar o CPF ou CNPJ completo de alguém que já recebeu nota, a tela procura na pasta de
notas a nota mais recente dele e completa os campos vazios do tomador (nome, inscrição municipal, e-mail, telefone) e
o endereço, com um aviso de qual nota vieram. O que você já digitou fica; com parte do endereço digitada, o endereço
não é mexido.

Um painel fixo ao lado (embaixo, em janela estreita) mostra, enquanto você digita, as **pendências** (clique leva ao campo),
o resumo de valores com o valor líquido estimado, a **prévia do IBS/CBS** (com as `[[aliquotas]]` da configuração; sem
alíquota para o ano, ela diz isso e aponta a aba Alíquotas) e o botão Emitir, desligado com o motivo ao lado enquanto
houver pendência. O erro aparece embaixo do campo, só depois de você passar por ele. O rascunho é salvo sozinho na pasta
de notas (`rascunho.json`) e volta ao reabrir; "Limpar" pergunta antes.

Emitir abre uma confirmação com o ambiente em destaque; **em produção ela só habilita depois de marcar "Entendo que esta
nota tem valor fiscal"**. O envio roda fora da tela e o pedido enviado fica congelado (mesmo número de DPS, mesma data e
hora): se a Sefin não responder, o formulário trava e "Tentar de novo" reenvia exatamente o mesmo pedido (a biblioteca
recupera a nota se ela já existir); "Desistir desta tentativa" avisa que a nota pode ter sido autorizada. O número da
DPS não avança na desistência: se a nota anterior existir, é ela que a Sefin devolve na emissão seguinte, e a tela
avisa quando os dados dela não são os do formulário (que fica como estava, para emitir de novo). Se a Sefin
rejeitar, os dados ficam e as mensagens aparecem no painel. Sem senha no cofre, a tela a pede (só para aquela emissão;
não é guardada). O que a tela não cobre (tomador no exterior, intermediário, comércio exterior, obra, evento, locação,
deduções, reembolsos, substituição, benefício municipal, suspensão, imunidade, destinatário diferente do tomador) se emite
pela linha de comando com o JSON completo. A interface foi conferida com um emissor de demonstração; a primeira nota
real por ela é a prova que falta (veja [Estado](#estado)).

### Notas

Item "Notas" da barra lateral (Ctrl+L). Lista as notas da pasta de notas, da mais recente para a mais antiga, lidas fora
da linha da tela e desenhadas só no que cabe na janela (a pasta pode ter milhares de notas): data, número da NFS-e, DPS
(série e número), tomador (o CPF aparece mascarado, `***.***.***-NN`; o CNPJ, inteiro), valor e situação (autorizada ou
cancelada). A busca (nome sem acento, CPF/CNPJ ou número; uma chave colada também acha a nota) e o filtro por situação
valem juntos. A lista se atualiza sozinha quando a Nova nota autoriza uma nota e quando um cancelamento termina; "Atualizar"
lê a pasta de novo e "Abrir a pasta" mostra a pasta de notas no gerenciador de arquivos do sistema. Na segunda linha,
o período ("Todo o período", "Este mês", "Mês passado", "Este ano", contados a partir de hoje) vale junto com a busca
e o filtro, e "Exportar a lista" pergunta uma pasta e grava nela o XML de cada nota que está na lista e a lista em
CSV (`notas.csv`, o mesmo formato de `rustnf notas listar --csv`): é o que se manda para a contabilidade no fim do
mês. Nada sai da pasta de notas.

Acima da lista, uma linha discreta dá os **totais do que está na lista** (a busca, o filtro e o período valem): `12 notas ·
R$ 3.959,40 autorizadas · 1 cancelada (R$ 120,00)`. A soma é em decimal exato; a cancelada vai à parte e nunca soma na
autorizada; a nota em análise fiscal conta como autorizada (ela segue valendo até o fisco decidir, como o DANFSe a imprime); a
substituída e, na NF-e, a denegada e a sem resposta ficam fora das duas somas e aparecem pelo motivo
(por exemplo "1 denegada e 2 sem resposta fora da soma"); valor ilegível é contado e fica fora da soma. A NF-e e a NFC-e têm a mesma linha.

**Pacote do mês para o contador** (botão ao lado de "Exportar a lista", também nas telas da NF-e e da NFC-e): abre um diálogo
com os três últimos meses fechados e "Outro mês", diz qual data vale (notas de serviço pela competência; NF-e e NFC-e pela
data de emissão), mostra quantas notas de cada modelo e os totais do mês ANTES de gravar, e "Salvar..." abre o "salvar como"
com o nome `notas-AAAA-MM.zip`. É o mesmo pacote de `rustnf notas exportar --zip`. Sem pasta de notas o botão fica desligado
e a tela explica.

**Conferir situação na Sefin** (botão da primeira linha): confere as notas que a lista mostra agora (a busca, o filtro e o
período da tela), uma de cada vez e uma consulta por vez, com pausa entre elas (200 ms), fora da linha da tela. Mostra o
andamento ("Conferindo 12 de 40...") e o botão **Parar**: o que já foi conferido fica gravado na pasta. Com mais de 50
notas, diz antes quanto tempo leva no mínimo (são pelo menos 6 consultas por nota) e pede confirmação. O resultado vem em
palavras: quantas notas mudaram de situação (de Autorizada para Cancelada, por exemplo), quantas já estavam iguais e, de
cada nota que não deu para conferir, o que aconteceu e o que fazer. A pasta nunca volta de cancelada para autorizada por
aqui: a divergência vai para as falhas, para você abrir a nota e conferir. A lista se atualiza sozinha. Pasta vazia, leitura com erro ("Tentar de novo") e busca sem resultado tem tela própria. Setas movem
a linha em foco, Enter abre o detalhe e Esc volta da página do detalhe.

O **detalhe** (ao lado da lista em janela larga; página em janela estreita) mostra os dados lidos do XML guardado: número,
chave de acesso em grupos de 5 com "Copiar a chave", datas, tomador (aqui o documento aparece inteiro), serviço, valores
e situação. XML ausente ou ilegível é dito sem derrubar a tela. Dele saem:

* **Abrir o DANFSe**: gera o PDF fora da tela (com a marca de cancelada, quando for o caso, e o canhoto da configuração),
  grava `<chave>.pdf` ao lado do XML (o nome sai só da chave conferida) e o abre no programa padrão do sistema. O PDF não
  entra no índice nem na numeração. "Mostrar na pasta" mostra o XML no explorador de arquivos e "Copiar o XML" põe o
  XML inteiro da nota na área de transferência (para colar num e-mail ou no sistema da contabilidade);
* **Cancelar a nota** (só nota autorizada): diálogo com o ambiente em destaque, o resumo da nota, o motivo (erro na
  emissão, serviço não prestado ou outros) e a justificativa, de 15 a 255 caracteres, com contador e erro embaixo do campo.
  Em produção o botão só habilita depois de marcar "Entendo que o cancelamento tem efeito fiscal". O envio é feito fora
  da tela, pelo mesmo fluxo de certificado e senha da emissão. Só o cancelamento **registrado** marca a nota como cancelada
  na pasta; rejeitado mostra as mensagens da Sefin e não marca. **Sem resposta**: o pedido tem sempre o mesmo identificador
  (a chave da nota mais o tipo do evento), então reenviar não cria um segundo cancelamento. Se o primeiro envio já tiver sido
  registrado, a Sefin recusa o reenvio por repetição: diante de uma recusa, o programa confere se a nota já tem o
  cancelamento e, tendo, mostra que ela já estava cancelada e marca a pasta. O diálogo oferece "Tentar de novo" (o mesmo
  pedido) e "Conferir na Sefin" (só consulta o evento de cancelamento da nota);
* **Pedir análise fiscal do cancelamento** (só nota autorizada do emitente): pede ao fisco que analise o cancelamento da
  nota; **não cancela a nota na hora**. Mesmo diálogo do cancelamento (ambiente em destaque, resumo, motivo, justificativa
  de 15 a 255 caracteres e, em produção, a marcação "Entendo que este pedido tem efeito fiscal e será analisado pelo
  fisco"). Registrado, a nota passa a "Em análise fiscal" na pasta e na lista. Sem resposta, o pedido **não** é reenviado
  às cegas (um segundo pedido poderia valer como outro): o diálogo oferece "Conferir na Sefin" (só consulta) e, se a Sefin
  disser que não há registro, "Tentar de novo". A ação fica sempre no detalhe e aparece também no desfecho do
  cancelamento recusado por prazo (E0822, Anexo II), já com o motivo e a justificativa que a pessoa escreveu;
* **Histórico na Sefin**: botão que consulta os eventos da nota (cancelamento, substituição, pedido de análise fiscal,
  decisão do fisco, manifestações) e os mostra do mais antigo para o mais novo, com data, quem registrou e o motivo.
  Só consulta; uma consulta por tipo de evento, com a mesma pausa do lote;
* **Usar como modelo**: leva tomador, serviço, descrição e valor da nota para a Nova nota (o que o XML permite ler; o resto
  fica vazio e a conferência da Nova nota aponta), com a competência de hoje. Se a Nova nota tiver algo digitado, pergunta
  antes de substituir; com uma tentativa de emissão pendente, não substitui.

### Nova NF-e (assistente de venda)

Na **Nova nota** (Ctrl+N) há, no alto, a escolha **NFS-e | NF-e (venda de mercadoria)**, a mesma da tela Notas, lembrada de
uma vez para outra. A NF-e é um assistente de cinco passos, em palavras de quem vende; o termo fiscal (CFOP, CST ou CSOSN,
`modFrete`, `indPres`...) é escolhido pelo programa a partir das respostas e **mostrado**, nunca escondido:

1. **Para quem**: CPF ou CNPJ (máscara e dígito verificador), nome, "Buscar endereço pelo CEP" (só no clique), se o cliente
   compra para uso próprio ou para revender, se tem inscrição estadual e como comprou (balcão, internet, telefone). Ao digitar o
   CPF ou o CNPJ de quem já recebeu uma NF-e, o cadastro é completado com a nota mais recente dele (só os campos vazios).
2. **O que vendeu**: busca no cadastro de produtos ou produto novo (NCM obrigatório: o programa não tem a tabela do NCM e diz
   isso), quantidade, valor, desconto, e "Detalhes fiscais" recolhidos.
3. **Como recebeu**: dinheiro, Pix, cartão, cheque, boleto ou a prazo em parcelas (fatura e duplicatas; o resto da divisão vai
   na última parcela, as datas andam de mês em mês).
4. **Como entrega**: balcão, o cliente busca, entrega própria ou transportadora (com os dados dela e os volumes).
5. **Conferir e enviar**: o resumo em palavras, os erros e avisos que a montagem da aplicação devolve traduzidos com o que fazer
   e um botão que leva ao passo, o aviso das regras que entram nos próximos 60 dias e recusariam a nota (com a data e o
   código), o ambiente em destaque e, **em produção, a marcação "Entendo que a nota tem efeito fiscal"**
   (sem ela o botão não habilita e nenhuma chamada sai). Sem senha no cofre, a tela a pede só para aquela operação.

**O que o programa escolhe, e de onde vem** (a tabela está em `crates/rustnf-gui/src/modelo/nfe_fiscal.rs`, com um teste que
confere cada CFOP na tabela da biblioteca e na vigência):

| pergunta | escolha | fonte |
|---|---|---|
| dentro do estado, outro estado, exterior | `idDest` 1, 2 ou 3 e CFOP 5.xxx, 6.xxx ou 7.xxx (o destino sai das UFs) | MOC 7.00, B11; tabela de CFOP |
| fabrica ou compra para revender | CFOP x.101 ou x.102; **para outro estado, a cliente que não tem inscrição, 6.107 ou 6.108** | tabela de CFOP do Portal da NF-e |
| venda para outro estado a consumidor final sem inscrição, no regime normal | a alíquota interna do ICMS do estado do cliente e o adicional do fundo de combate à pobreza (a pessoa digita; o programa não tem a tabela de alíquotas dos estados): a nota leva o DIFAL, que a biblioteca calcula (alíquota interestadual de 4, 7 ou 12% e partilha do ano) e a tela mostra em "ICMS para o estado do cliente (DIFAL)"; no Simples (CRT 1) e com CST de isenção ou não tributação a nota não leva | MOC 7.00, NA01 a NA17 e rejeição 694; Convênio ICMS 236/2021 |
| ICMS já cobrado antes (só quem revende) | CFOP 5.405 ou 6.404, CSOSN 500 ou CST 60 (base, alíquota e valor retidos a pessoa digita) | tabela de CFOP; MOC, N12 e N12a |
| regime (CRT) | CSOSN com o CRT 1 e 4 (Simples e MEI), CST com o 2 e o 3 | MOC, C21, N12 e N12a; a biblioteca recusa o resto |
| paga ICMS na venda (regime normal) | CST 00; a alíquota a pessoa digita (o programa não chuta a do seu estado) | MOC, N12 |
| PIS e COFINS | CST 49 no Simples (LC 123/2006, art. 13); CST 01 no regime normal, com 0,65% e 3% (cumulativo) ou 1,65% e 7,6% (não cumulativo) | Leis 9.715/1998, 9.718/1998, 10.637/2002 e 10.833/2003 |
| como entrega | `modFrete` 9 (balcão), 4 (o cliente busca), 3 (própria), 0, 1 ou 2 (transportadora) | MOC, X02 |
| como comprou | `indPres` 1, 2, 3 ou 9; nas não presenciais, `indIntermed` 0 | MOC, B25a |
| como pagou | `tPag` 01, 17, 03, 04, 02, 15 (a prazo: `indPag` 1 e `cobr`); cartão e Pix levam o grupo `card` com `tpIntegra` 2 | MOC, YA03 e YA04a-20 (rejeição 391); esquema PL_010h v1.03 (`card` de cartões, Pix e outros pagamentos eletrônicos) |

**Quando a pergunta simples não decide, a tela mostra as opções e a pessoa escolhe**: o regime do PIS e da COFINS no regime
normal (cumulativo ou não, se a configuração não diz), o ICMS (as opções do regime), a inscrição estadual do cliente CNPJ, o
frete por transportadora (quem paga), o CFOP quando o cliente é isento de inscrição ou compra mercadoria com ICMS já cobrado antes sem ser contribuinte (a tabela tem duas opções). **Detalhes fiscais**: CFOP, CST ou CSOSN e CST do PIS e da COFINS podem ser digitados;
o que a pessoa digita vale no lugar da tabela e **nunca é sobrescrito** (mudar a origem, o ICMS ou o cliente não o desfaz).

**Imposto Seletivo.** No produto que está na lista oficial (bebidas alcoólicas e açucaradas, cigarros, veículos e outros), o
cartão pergunta se a empresa compra pronto e revende (`410003`) ou se fabrica ou importa (`000001`); as outras situações da
tabela ficam em Detalhes fiscais. A tela só pede o que a situação exige (teor alcoólico, litros do pequeno produtor, alíquota do
veículo, base e vintenas do cigarro) e mostra a conta. A base vazia é o valor da venda menos o desconto e o ICMS destacado (LC
214/2025, arts. 415 a 417); onde a lei manda outro valor, a pessoa digita. A partir do início da cobrança (01/03/2027), o imposto
soma no total, no pagamento e nas parcelas. A tela **Produtos** guarda a resposta desde já. **Fica de fora:** a venda que
destaca ICMS e paga Imposto Seletivo ao mesmo tempo (a tela diz e não emite; use o pedido em JSON) e, no Caixa, a venda que paga
o imposto (emita pela Nova NF-e; a revenda do produto já tributado sai normalmente).

**NCM sem sair do programa**: no cartão do produto da Nova NF-e e na tela **Produtos**, "Buscar NCM" abre a busca na tabela oficial embutida (a mesma de `rustnf nfe ncm`), já com a descrição do produto: por palavras, sem acento, ou pelos primeiros dígitos, só os NCM vigentes hoje, cada um com a árvore da descrição (do capítulo ao subitem). A pessoa clica no que combina; a tela nunca escolhe sozinha, nem quando a busca acha um só. Embaixo do campo aparece o que o código digitado é; o código fora da tabela ou fora de vigência é aviso (rejeição 778), não impede a nota: a tabela embutida envelhece e a SEFAZ decide. Para não esperar uma versão nova do programa, "Atualizar a tabela" no mesmo diálogo (ou `rustnf nfe ncm --atualizar`) baixa a tabela do Portal Único, só no clique, e grava na pasta de notas; a linha de comando, o servidor, o assistente e a janela passam a usar a mais nova entre a baixada e a embutida.

**Classificação do IBS/CBS sem sair do programa**: na empresa sem inscrição estadual (contribuinte só do IBS e da CBS), os detalhes fiscais do produto têm o campo `cClassTrib` (vazio vale 000001, tributação integral) e o botão "Buscar classificação": a busca na tabela oficial de classificação tributária embutida, por palavras (sem acento: "cesta básica", "medicamentos") ou pelos primeiros dígitos, só com as classificações que valem na NF-e hoje. A pessoa clica na que combina; a tela nunca escolhe sozinha. Embaixo do campo aparece o nome oficial do código digitado, ou por que ele não serve (fora da tabela, só de outro documento, fora de vigência). **Pelo NCM do produto**, o mesmo diálogo mostra antes o que a LC 214/2025 diz dele: cada item dos anexos que cita o NCM (Anexo I, item 8: "Café da posição 09.01..."), com o texto da lei, que traz as condições que o código não decide, e as classificações daquele anexo que valem na NF-e, para clicar; se a lei não cita o NCM, o diálogo diz. Os itens vêm do texto compilado oficial do Planalto (a redação revogada fica de fora; o Anexo XIV foi revogado pela LC 227/2026), com as exceções escritas em cada item ("exceto os produtos da subposição 0306.11"); o anexo de cada classificação vem da própria tabela oficial.

**Cadastro de produtos**: o mesmo de `rustnf produtos`, da API e do assistente (`cadastros/produtos.json` na pasta de notas,
veja [Cadastros de clientes, de serviços e de produtos](#cadastros-de-clientes-de-serviços-e-de-produtos)). Os produtos novos de
uma nota **autorizada** entram nele (a pessoa pode desmarcar "Guardar este produto"), com o NCM, a origem e o detalhe fiscal
que ela fixou; o produto sem código ganha o código da descrição. O ICMS escolhido em palavras ("sem destaque", "já cobrado
antes"...) vira o CST ou o CSOSN do regime da `[nfe]`, e volta a ser a mesma escolha na tela; o que a tela não mostra (GTIN,
cBenef, IBS/CBS, alíquotas do PIS e da COFINS, e a EXTIPI fora do Imposto Seletivo) fica como a linha de comando gravou. O preço com mais de 2 casas
aparece vazio na tela, que não arredonda calada. A tela **Produtos** (barra lateral) lista, busca, edita e apaga. Até a 0.22 o
programa tinha um cadastro só dele (`produtos.json` na raiz da pasta de notas): na primeira leitura ele passa sozinho ao cadastro
comum (o que o cadastro comum já tem vence; código com barra vira hífen, e a tela avisa) e fica guardado como
`produtos.json.migrado`. **Nota anterior como modelo**: no detalhe da NF-e, "Usar como modelo" lê o XML guardado e preenche o assistente
(cliente, produtos, pagamento, entrega); número, data e protocolo não se copiam e o que não dá para ler fica vazio, para a
conferência apontar. Com o assistente preenchido, pergunta antes de substituir.

**Sem resposta e contingência.** A aplicação grava a nota como pendente **antes** de enviar. Se a SEFAZ não responde, a tela diz
que a nota PODE ter sido autorizada e oferece **Retomar** (consulta a MESMA chave e só reenvia a MESMA nota); não há "emitir de
novo". Rejeitada: o motivo em palavras, o passo onde se corrige e o número continua livre. **EPEC**: no passo final, "Verificar a
SEFAZ" só pergunta o status; se o serviço está parado ou não responde, a tela explica o que é a contingência, pede o motivo
(15 a 255 letras) e oferece "Emitir em contingência (EPEC)", com a marcação em produção. Depois diz que a **mesma nota** tem de
ser transmitida à SEFAZ da UF em até 168 horas (MOC 7.00, Visão Geral, 3.3.6): Notas, aba NF-e, Retomar. **A contingência não é
oferecida enquanto há nota sem resposta na pasta**: o EPEC é outra nota (outro número e outra chave) e, com uma pendente, seria
a gêmea da primeira, que a SEFAZ pode já ter recebido; a aplicação hoje não impede isso, então a tela impede. O rascunho (`rascunho_nfe.json`, arquivo próprio) volta ao reabrir a janela.

Na tela Notas, a NF-e mantém lista, detalhe, DANFE, "Conferir na SEFAZ", cancelar, carta de correção e inutilizar. Nas
Configurações, a seção **NF-e** tem o ambiente próprio, UF, IE, regime, série, endereço, contingência SVC, canhoto e tempos, e o
botão "Testar conexão com a SEFAZ"; o certificado é o da NFS-e. O programa não conta o prazo de cancelamento: o prazo vencido volta
da SEFAZ como recusa 501. Exemplo de demonstração (sem rede): `--nfe-evento registrado|rejeitado|sem-resposta` e
`--nfe-emissao autorizada|rejeitada|sem-resposta|fora|epec-recusada`; a pasta de ensaio ganha NF-e de exemplo e um cadastro com três produtos.
A primeira NF-e real pela interface é a prova que falta (veja [Estado](#estado)). Fora do assistente (vão pela linha de comando): venda ao exterior, IPI,
venda por intermediador, valor unitário com mais de duas casas, ST com cálculo próprio, devolução e nota complementar.

### Caixa (NFC-e)

Item "Caixa" da barra lateral (também o seletor "NFC-e" da Nova nota). É a venda rápida do balcão, para quem está com o
cliente na frente: tudo cabe numa tela e o teclado faz o caminho inteiro.

* **Busca** pelo código ou pelo nome no cadastro de produtos da NF-e (o mesmo arquivo `produtos.json`); a quantidade é a do
  campo ao lado (vazio = 1; aceita `0,5`). Enter põe o primeiro produto achado (o código exato ganha). "Produto novo" (ou
  Enter numa busca sem resultado) cadastra nome, preço e o **NCM de 8 dígitos, obrigatório**, e já põe no cupom.
* **Cupom** com o total grande, mais e menos por linha, tirar o item, **desconto** (rateado entre os itens, porque a nota o
  declara por item) e **CPF na nota?** opcional (máscara e conferência do dígito, como na NFS-e).
* **Pagamento**: dinheiro, Pix, cartão de crédito e de débito, em mais de uma forma. O campo "valor recebido" vazio lança o que
  falta; Enter nele lança dinheiro. O **troco** é calculado (só o dinheiro devolve troco) e vai na nota. Ctrl+Enter emite.
* **Depois de autorizada**, o cupom (DANFC-e) sai como arquivo: "Abrir o cupom" (PDF de bobina, no programa do sistema) e "Salvar
  para a impressora (ESC/POS)". **O programa não fala com a impressora**: só gera o arquivo. O caixa já fica pronto para a
  próxima venda e o rascunho do cupom em andamento sobrevive a fechar a janela.
* **Rejeitada**: o motivo em palavras e, quando a biblioteca tem orientação para o código, o guia (o que houve, o que fazer,
  o produto e o campo, a fonte); o número volta livre e o cupom continua para a correção. **Sem resposta**: a nota fica
  pendente e só o Retomar a resolve (consulta a mesma chave; nunca uma segunda NFC-e para o mesmo cupom). **SEFAZ fora antes de
  enviar**: a venda sai sozinha em **contingência off-line**; o cupom vale e a tela diz até quando a nota tem de ser transmitida
  (o prazo que a aplicação calcula, MOC 7.00, Anexo IV).
* **Fechar o caixa** lista as NFC-e por transmitir (off-line, com o prazo, e as sem resposta) e tem "Transmitir agora" (a
  mesma retomada). O fechamento avisa, não impede. Na off-line que a SEFAZ **recusou**, "Corrigir esta venda" traz a venda
  de volta ao cupom, com os dados fiscais que estão agora em Produtos (corrija lá o NCM, o CFOP ou o
  código do ICMS; o valor dele não muda): ela sai com a mesma chave, e o cupom novo vai para o cliente.
* **Produção**: o ambiente do cupom é o de `[nfce].ambiente` (o selo da janela mostra o dele, que pode diferir do da NF-e). A
  primeira venda da sessão em produção pede "Entendo que a nota tem efeito fiscal" e a marcação vale até fechar a janela ou
  trocar o ambiente (por cupom o caixa ficaria lento; o selo vermelho fica sempre à vista). Sem a marcação, nenhuma chamada sai.

Em **Configurações, NFC-e**: ambiente e série do cupom, versão do QR Code, `idCSC`, largura da bobina, colunas do ESC/POS e o
motivo da contingência. O **CSC** é um campo de senha que grava **no cofre do Windows** (nunca no arquivo, em log, em erro, na
tela nem na nota): a tela só diz "guardado" ou "não guardado" e tem "Apagar". O QR Code versão 3 (padrão) não usa CSC; a
versão 2 usa, e com o cofre desligado (`RUSTNF_COFRE=desligado`) a tela explica que o CSC não pode ser guardado e o caixa explica
por que não emite. O CSC se pega no portal da SEFAZ da sua UF (área do contribuinte, NFC-e), junto com o número dele, o `idCSC`.

Em **Notas** o seletor passa a ser "NFS-e | NF-e | NFC-e": a lista da NFC-e reusa a da NF-e (a off-line aparece como "sem
internet"), com o detalhe, "Abrir o cupom", "Conferir na SEFAZ", "Cancelar a nota" (com o aviso do prazo nacional de 24 horas
ANTES de enviar, sem bloquear: quem decide é a SEFAZ da UF) e "Retomar". A NFC-e não tem carta de correção e a aplicação não
inutiliza números do modelo 65, por isso esses dois não aparecem.

### Consultar

Item "Consultar" (Ctrl+K). Dois modos: **pela chave de acesso** e **pela série e número da DPS**. Na DPS, o município e
o CNPJ (ou CPF) vêm do `[emitente]` da configuração e a série vazia vale a do `[emitente]` (ou 1); a biblioteca monta e
valida o Id de 45 posições, a Sefin diz que nota a DPS gerou e a tela consulta essa nota. A nota devolvida só vale se for a da
DPS pedida. O campo da chave aceita a chave colada com espaços e pontuação, mostra-a em grupos de 5 e diz
embaixo do campo o que falta ou por que não confere (tamanho, formato e dígito verificador, pela biblioteca). Enter no
campo consulta. A consulta é feita fora da tela, com o certificado, e **não altera nada** na Sefin. O resultado é o mesmo
detalhe das Notas, mais: se a nota tem cancelamento registrado (o XML da nota não diz; a tela consulta o evento e, se não
conseguir saber, avisa); se ela já está na pasta de notas, ou o botão "Guardar na pasta de notas" (só para nota do
emitente da configuração; nota de outro emitente não é guardada); "Abrir o DANFSe" (nota que não está na pasta pergunta
onde salvar); e Cancelar. A nota devolvida só vale como resultado se a chave dela for a que se pediu. Não encontrada, sem
resposta e erro têm cada um o seu texto, com "Tentar de novo" quando faz sentido.

**Nota recebida.** Quando a nota é de outro emitente e o tomador é o documento do emitente da configuração (o do
certificado a usar), o resultado oferece **Confirmar que o serviço foi prestado** e **Recusar esta nota** (com um dos
motivos da biblioteca; a justificativa só é obrigatória no motivo "Outros"). O texto do diálogo explica o efeito: a
manifestação fica registrada na nota e não cancela nada, porque o cancelamento é do emitente. Mesmos desfechos e a mesma
confirmação em produção do cancelamento. Nota de outro emitente sem ser o tomador não tem nenhuma ação de evento.

### Prévia

Item "Prévia" (Ctrl+P). Calculadora avulsa do IBS e da CBS, sem emitir nada e sem precisar de certificado nem de pasta de
notas: valor do serviço, desconto incondicionado, data do fato gerador (o ano decide as alíquotas), `cClassTrib` (com busca
por texto na tabela oficial e o nome ao lado), regime simulado (começa pelo do emitente) e, se houver, o ISSQN, o PIS e a
COFINS que saem da base. Usa as `[[aliquotas]]` da configuração; sem alíquota para o ano ela diz isso e aponta a aba
Alíquotas. Mostra a base de cálculo, a alíquota efetiva e o valor do IBS estadual, do IBS municipal e da CBS, e os totais,
com os avisos e as recusas da biblioteca. Fora da tela, porque não se digita ou não faz sentido numa calculadora avulsa:
desconto condicionado, documentos de ajuste da base, salão parceiro e locação (os mesmos casos de `rustnf calcular` com o
JSON completo).

Para clicar em tudo sem falar com a Sefin, há o exemplo `demonstracao` (feature `demonstracao`, desligada por padrão; o
executável normal não tem como entrar nesse modo). Ele abre a mesma janela com um emissor que não usa a rede, com selo e
título próprios. A nota "autorizada" entra de verdade na pasta de notas do arquivo de configuração: use uma pasta de
ensaio. A consulta (pela chave e pela DPS) devolve as notas que a demonstração autorizou e as que estão nessa pasta; o
cancelamento e os pedidos de evento seguem um roteiro, como a emissão (`--cancelamento`, `--evento`). O cancelamento
`rejeitado` reproduz a recusa por prazo (o E0822, com o texto do Anexo II). A demonstração também "recebeu" uma nota de
outra pessoa, com o emitente das Configurações como tomador: ao abrir, o exemplo escreve a chave dela, para você colar em
Consultar e ver Confirmar e Recusar. Os eventos que a demonstração "registrou" voltam no histórico da nota.

```
cargo run -p rustnf-gui                      # modo de depuracao
cargo run -p rustnf-gui -- --config rustnf.toml
cargo build --release -p rustnf-gui          # no Windows, precisa do fxc.exe do Windows SDK

# sem falar com a Sefin: --resultado autorizada (padrao), rejeitada ou sem-resposta (emissao);
# --cancelamento e --evento registrado (padrao), rejeitado ou sem-resposta; --atraso-ms 1200 e a demora de cada "envio";
# --nfce-emissao autorizada (padrao), rejeitada, sem-resposta ou fora (a venda do Caixa; fora = off-line)
cargo run -p rustnf-gui --features demonstracao --example demonstracao -- --config ensaio.toml --resultado autorizada --cancelamento registrado
```

A compilação **release** no Windows precisa do `fxc.exe` (compilador de shaders do Windows SDK): deixe-o no `PATH` ou
aponte a variável `GPUI_FXC_PATH` para ele. O modo de depuração não precisa. Para o executável não depender do
Visual C++ Redistributable, compile com `RUSTFLAGS="-C target-feature=+crt-static"` (é o que o fluxo de release
faz, e ele confere as dependências do executável antes de empacotar). A primeira compilação é demorada (centenas
de crates). O mapa do programa para Windows: `crates/rustnf-gui/src/modelo` (estado dos formulários, máscaras, conferência
campo a campo, passos do primeiro uso, lista das notas, detalhe, cancelamento, consulta e prévia avulsa; sem janela e
testável em qualquer sistema), `src/servicos.rs` e `src/servicos` (arquivo, cofre, certificado, conexão, pasta de notas,
DANFSe, cancelar e consultar) e `src/telas` (só desenho).

### Clientes e serviços

Item "Clientes e serviços" da barra lateral. É a tela dos [cadastros](#cadastros-de-clientes-de-serviços-e-de-produtos) que a linha de comando, o servidor e o assistente de IA também usam, na pasta de notas (sem ela, a tela explica e leva às Configurações). Duas abas, **Clientes** e **Serviços**, com a busca da aplicação, o documento **mascarado** na lista (inteiro só no formulário de edição) e "Cliente novo" e "Serviço novo". O formulário mostra o erro do cadastro ao lado do campo que ele nomeia (CPF/CNPJ com o dígito conferido ao sair do campo, e-mail, inscrição estadual, código de tributação...), sugere o apelido pelo nome, tem o botão de CEP (só no clique), a busca do código na Lista Nacional e a sugestão de NBS, cIndOp e cClassTrib da Nova nota, e o cliente do exterior (NIF no lugar do CPF/CNPJ). O apelido (ou código) de um cadastro que já existe não muda. "Importar ou exportar" mostra antes quantos cadastros entram ("12 clientes novos, 3 trocados"), com "substituir os que já existem" desligado de início; se uma linha for recusada, todas são listadas e nada entra.

Na **Nova nota**, "Escolher cliente" e "Escolher serviço" abrem a busca do cadastro; a pessoa clica em um (o programa nunca escolhe sozinho) e os campos vêm pela mesma conversão do pedido por referência, com a pergunta "Trocar os dados do tomador pelos do cadastro Padaria?" quando algo digitado seria trocado. O valor digitado e a alíquota digitada ficam; a alíquota do ISS só vem quando o regime a leva na nota. Na **Nova NF-e**, "Escolher cliente" faz o mesmo (o indicador da inscrição estadual vira a escolha de contribuinte). "Guardar como cliente" e "Guardar como serviço" abrem o formulário já preenchido e não gravam nada sem Guardar. O pedido que sai continua sendo o dos campos preenchidos, sem referência ao cadastro: a nota não muda se o cadastro mudar depois. O cliente do exterior só cabe na NFS-e pelo assistente; a Nova nota e a Nova NF-e o recusam em palavras.

### Pedidos do assistente

A tela dos pedidos que um agente de IA preparou (o token de preparar, ou o `rustnf mcp`, que prepara por padrão), no menu lateral com
o número dos que esperam a sua confirmação; o Início tem uma linha com o mesmo número e o botão para abri-la. Ela lê a mesma pasta
de notas que o servidor e o `rustnf mcp` (`<pasta>/aguardando/`), de novo ao abrir, pelo botão Atualizar e a cada 30 segundos (só
lê a pasta; não fala com a rede). Sem pasta de notas configurada, a tela explica que os pedidos moram nela.

* **A lista** mostra primeiro o que espera e depois o que já foi decidido, do mais novo para o mais antigo: quando foi pedido, o que
  (emitir NFS-e, NF-e ou NFC-e, cancelar, evento...), o cliente (documento sempre mascarado), o valor, quem pediu (o nome que o
  chamador **declarou**: ninguém confere) e por onde, até quando vale e a situação (aguardando, em andamento, confirmado, recusado,
  expirado, falhou). Há busca. "Limpar decididos antigos" apaga só os decididos há mais de 30 dias.
* **O detalhe** é a prévia que o programa montou ao preparar o pedido (nada é recalculado): o ambiente em destaque, o emitente, o
  cliente, o serviço ou os itens, os valores, os tributos, os avisos e o que os limites dizem, e quem pediu, quando e até quando
  vale. Em janela estreita ele é uma página.
* **Confirmar** (só em pedido que espera) abre o diálogo com a frase do que vai acontecer; pede a senha do certificado se ela não
  estiver no cofre; mostra os passos e termina em palavras: autorizada (com o número, a chave e o botão para ver em Notas),
  recusada pela Sefin ou pela SEFAZ (com o motivo), sem resposta (com o que fazer) ou recusada antes de enviar. Clicar duas vezes
  envia uma só: o pedido é reservado antes da rede. Se a nota passa do limite configurado em `[limites]`, o programa diz qual
  estourou e oferece "Confirmar mesmo assim", que pergunta de novo antes de enviar e fica no registro.
* **Recusar** pede o motivo (obrigatório) e o grava no pedido, que o assistente lê.
* **Registro**: a segunda aba lista o mês escolhido, da linha mais nova para a mais antiga: quando (hora local), por onde (linha
  de comando, API, assistente por MCP local ou em rede, programa para Windows), quem pediu, o que, o alvo, o valor e o resultado. Só leitura; o
  arquivo nunca guarda CPF ou CNPJ inteiro.
* **Vendas do Stripe** (com a ponte do Stripe ligada, ou com alguma venda esperando): as vendas pagas que não viraram nota
  sozinhas, da mais antiga para a mais nova, com o valor, quando foi paga, o que faltou e o código da venda no Stripe (com o
  botão de copiar, para achá-la no painel). "Já resolvi" pede a confirmação e tira a venda da lista, com a linha no registro.

Na demonstração (`--features demonstracao`), `--aguardando normal|vazio` semeia a pasta de ensaio com pedidos criados pela própria
camada de aplicação (uma NFS-e em produção restrita, uma NF-e em produção, um cancelamento, um já confirmado, um recusado, um
expirado e um que estoura o limite de R$ 1.000,00 por nota); confirmar autoriza sem rede.

## Ambientes

| ambiente | `--ambiente` | `tpAmb` | Sefin Nacional |
|---|---|---|---|
| produção | `producao` | 1 | `https://sefin.nfse.gov.br/sefinnacional` |
| produção restrita | `restrita` | 2 | `https://sefin.producaorestrita.nfse.gov.br/SefinNacional` |

A NF-e usa os ambientes da SEFAZ, escolhidos em `[nfe].ambiente`: `homologacao` (`tpAmb` 2, o padrão) e `producao`
(`tpAmb` 1); os endereços de cada UF vêm da tabela oficial do Portal Nacional da NF-e.

A produção restrita é o ambiente de testes da Sefin: use-a até o fluxo estar certo. A DPS e a nota ficam presas ao
ambiente em que foram feitas (regra E0006).

## Como testar sem certificado

* `dps montar`, `dps conferir`, `calcular` e `danfse` não precisam de certificado nem de rede.
* Os testes automáticos geram certificados A1 autoassinados em memória (feature `cert_a1_teste`; nunca valem no
  fisco), usam transporte de teste no lugar da Sefin e comparam o XML gerado, texto a texto, com os contratos em
  `crates/rustnf/tests/casos/`. Nenhum teste usa rede nem porta fixa.

```
cargo test -p rustnf --test nfse_nacional
cargo test -p rustnf --test reforma_previa
cargo test -p rustnf --test nfse_sefin
cargo test -p rustnf --test danfse
cargo test -p rustnf-cli
cargo test -p rustnf-app
cargo test -p rustnf-gui
cargo test -p rustnf --test higiene
```

## Contribuir e segurança

Veja [CONTRIBUTING.md](CONTRIBUTING.md) (testes, contrato para mudar regra, teste de higiene) e
[SECURITY.md](SECURITY.md) (como relatar vulnerabilidade, o que é segredo). Plano em `docs/ROADMAP.md`; fontes
oficiais em `docs/FONTES.md`; histórico em `CHANGELOG.md`.

## Licença

[Mozilla Public License 2.0](LICENSE) (`MPL-2.0`). Em resumo: pode usar, inclusive dentro de software fechado; quem
DISTRIBUIR uma versão com arquivos do `rustnf` modificados tem de manter o aviso da licença e disponibilizar o código
desses arquivos sob a MPL 2.0. O texto que vale é o do arquivo `LICENSE`.
