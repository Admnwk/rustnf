# Roadmap

## Feito

* Biblioteca: `reforma`, `nfse` (DPS, eventos, leitura, Lista Nacional, correlação) e `assinatura`, com os contratos
  em `tests/casos/`.
* Cliente da Sefin Nacional (feature `sefin`), testado com transporte de teste.
* DANFSe em PDF (feature `danfse`, NT 008): conteúdo, leiaute e página conferidos por contrato em `tests/casos/danfse.json`.
* Motor de PDF do DANFSe com menos dependências: a página, que a biblioteca já calcula como lista de operações de
  desenho, passa a ser escrita direto em PDF com o `krilla` (sem o Typst, sem fonte do sistema, mesma entrada gera os
  mesmos bytes). A árvore de dependências da biblioteca com `sefin` e `danfse` caiu de 387 para 207 crates.
* Prévia do IBS/CBS do serviço (`reforma::previa`): base de cálculo e tributos, com os casos de teste da calculadora
  oficial como contrato. Fora dela, com recusa explícita: compra governamental, tributação regular e cClassTrib de
  alíquota fixa ou uniforme setorial sem a alíquota informada.
* Teste de higiene (`tests/higiene.rs`), CI e `cargo deny`.

* Binário `rustnf` (`crates/rustnf-cli`): linha de comando, API HTTP e servidor MCP (Streamable HTTP, JSON-RPC 2.0,
  especificação 2026-07-28 com compatibilidade para `initialize` da 2025-11-25).

* Camada de aplicação (`crates/rustnf-app`) compartilhada: operações, arquivo de configuração TOML, cofre da senha do
  certificado (Gerenciador de Credenciais do Windows) e pasta de notas com a numeração da DPS. A linha de comando, a
  API HTTP, o MCP e a interface de desktop usam a mesma camada e o mesmo arquivo: emitente, numeração, pasta de notas
  e alíquotas valem igual nas quatro.

* Interface de desktop (`crates/rustnf-gui`, GPUI, só Windows): primeiro uso em três passos, Início, Configurações
  completas (emitente, Sefin Nacional, certificado e senha no cofre, notas, DANFSe, alíquotas, tema), teste do certificado
  e da conexão com a Sefin, selo do ambiente e estado do certificado sempre visíveis. Usa a mesma camada de aplicação e o
  mesmo arquivo de configuração do binário.

* Interface de desktop, **Nova nota**: formulário do caso comum com sugestão pela correlação, conferência ao vivo, prévia do
  IBS/CBS, rascunho, confirmação (explícita em produção) e emissão com pedido congelado e reenvio seguro. Testada com um
  emissor de demonstração: nenhuma nota real foi emitida por ela.

* Interface de desktop, **Notas**, **Consultar** e **Prévia**: lista da pasta de notas com busca e filtro, detalhe, DANFSe,
  cancelamento, "usar como modelo", consulta pela chave e calculadora avulsa do IBS/CBS. Testadas com o emissor de
  demonstração: nenhuma nota real foi emitida, consultada nem cancelada por elas.

* Consulta de DPS, consulta de evento, registro de eventos do contribuinte (como o pedido de análise fiscal, 101103) e
  conferência em lote da situação das notas contra a Sefin (cancelada, substituída, em análise fiscal), na camada de
  aplicação, na linha de comando, na API HTTP e no MCP, testadas com transporte de teste: nenhuma consulta nem evento real
  foi feito.

* Interface de desktop, eventos na tela: conferir a situação das notas em lote (com andamento e Parar), histórico de
  eventos de uma nota, pedido de análise fiscal do cancelamento, consulta pela série e número da DPS e, para a nota
  recebida, confirmar e recusar. Testada com a demonstração e a janela de teste: nenhuma consulta nem evento real foi
  feito pela interface. O pedido de análise fiscal é oferecido no desfecho do cancelamento recusado por prazo (E0822) e
  como ação do detalhe.

* Interface de desktop, **NF-e (modelo 55)**: configurar a NF-e, ver as notas da pasta, abrir o DANFE, conferir na SEFAZ, cancelar,
  corrigir por carta, inutilizar números, retomar a nota sem resposta e **emitir por um assistente de cinco passos** (cadastro de
  produtos, nota anterior como modelo, contingência EPEC). Testada com testes automáticos e a janela de teste do GPUI: nenhuma
  NF-e real, nenhuma SEFAZ real e nenhum certificado real pela interface. **Fica para as próximas entregas:** no assistente,
  a venda ao exterior, o IPI e a venda por intermediador. Os documentos recebidos já estão no programa para Windows (NF-e recebidas, abaixo).

* **O EPEC no lugar de uma NF-e que ficou sem resposta** (programa para Windows, linha de comando, API HTTP e MCP). O EPEC sai com o
  **próximo número livre**, e não com o da nota sem resposta: é o que o Manual de Contingência da NF-e manda (MOC 7.00, Anexo III,
  item 2.3.3: toda NF-e pendente de retorno recebe nova numeração para sair em contingência, para o EPEC não ser rejeitado se a
  primeira tiver sido autorizada; Visão Geral, 3.3.1: o EPEC leva número diferente de qualquer NF-e transmitida com outro
  `tpEmis`). A nota sem resposta fica **ligada** ao EPEC no índice (`substituida_por` nela, `substitui` nele) e a retomada passa a
  só **consultá-la**, nunca reenviá-la (reenviar poderia deixar duas notas autorizadas para uma venda). Pelo que a SEFAZ responde,
  a norma manda: se a autorizou, **cancelar** a nota (o caminho de sempre); se a SEFAZ não a tem (217), **inutilizar** o número
  dela, e só esse caso entra numa faixa a inutilizar (a nota sai da pasta com a faixa e o XML assinado fica guardado em
  `nfe/inutilizacao/<ano>/`). Em AC, BA e SP o pedido de inutilização não se aplica mais (Ajuste SINIEF 40/2026): lá a nota sai
  da pasta quando a SEFAZ diz duas vezes, com 1 hora entre elas, que não a tem, com o XML em `nfe/puladas/`. A substituição é conferida antes de qualquer rede (nota da pasta, pendente, do mesmo emitente e do
  mesmo ambiente, ainda não substituída) e o EPEC recusado não deixa vínculo. No programa para Windows,
  a tela da nota que ficou sem resposta oferece isso e diz o que fazer com a primeira.

* Entrega: interface compilada e testada no Windows pelo CI; fluxo de release que monta os executáveis (Windows sem
  dependência do Visual C++ Redistributable, e Linux só com a linha de comando) e abre a release como rascunho.

## Próximo

**Em andamento: NF-e (modelo 55)**, em fases, uma por vez. A NF-e já é enviada pela biblioteca (feature `nfe_sefaz`) e tem aplicação e linha de comando; uma NF-e simples foi autorizada e cancelada na homologação de uma SEFAZ real (29/11/2026); sem data prometida.

* Base (feature `nfe`): chave de acesso de 44 posições, calendário das Notas Técnicas, leitura do XML autorizado e
  tabela de `cStat`. Feita nesta frente.
* Montagem e assinatura do modelo 55 (feature `nfe`): leiaute 4.00, regras do MOC e das NT conferidas antes do envio,
  IBS/CBS de mercadoria, Simples Nacional. Feita nesta frente.
* Grupos da montagem: combustível, medicamento e rastreabilidade do item, cobrança, transporte completo (transportadora,
  retenção do ICMS, veículo, reboques, vagão, balsa, volumes e lacres), exportação e compra, o conserto do DIFAL (UF da
  entrega e combustível nas regras 694 e 695) e o canal de avisos da montagem (PIS/COFINS por regime e Simples sem regime
  regular). Feita nesta frente. **Fica para a próxima:** imposto de importação (`II`, `DI`, `adi`),
  `detExport`, armamento, `NVE`, `ISSQN` e `ISSQNtot`, `retTrib`, `obsCont` e `obsFisco`, `procRef`, `cana`,
  `agropecuario`, `impostoDevol` e o QR Code do DANFE simplificado. Sem tabela publicada à parte não há conferência do
  código do produto da ANP (761), do combustível da tabela monofásica (908 e 909 pela tabela), do CFOP de combustível
  (660), do CFOP e do município da retenção do transporte (722 e 288) nem da inscrição estadual da transportadora (544).
* Imposto Seletivo na montagem (NT 2026.013 v1.00 e IT 2026.004 v1.00): tabelas cClassTribIS e NCMIS, conta do item,
  grupo `IS`, `ISTot` e as rejeições 1011 a 1017, 1073, 1075 e 1117 (a 1013, só na NF-e 55, pela data da NT). As regras 1018,
  1019 e 1103 aparecem tachadas na NT e não valem. **Fica para quando sair:** conferir o grupo com o esquema XSD oficial do
  leiaute novo. **Fica de fora:** o Imposto Seletivo na importação (o fator da tabela NCMIS) e, no programa para Windows, a
  venda que destaca ICMS e paga o Imposto Seletivo ao mesmo tempo.
* ICMS monofásico sobre combustíveis (CST 02, 15, 53 e 61, NT 2023.001 v1.60) na montagem: grupos do item, totais do
  `ICMSTot` e as regras 959, 508, 767, 768, 769, 962 e 964. Feita nesta frente. **Fica de fora:** a conferência do `cProdANP`
  com a Tabela de Combustíveis Monofásicos (960, e 959 pela tabela), que é publicada à parte.
* Webservices da SEFAZ, parte 1 (feature `nfe_sefaz`): tabela oficial de endereços, SOAP 1.2 com certificado A1, status do
  serviço, autorização síncrona (e assíncrona até o corte da NT 2023.002 v1.02), retorno do recibo, consulta pela chave e
  recuperação da nota enviada sem resposta. Feita nesta frente.
* Webservices da SEFAZ, parte 2 (feature `nfe_sefaz`): cancelamento, carta de correção, EPEC, eventos da apuração do
  IBS/CBS da NT 2025.002 v1.53 (13 tipos mais o cancelamento de evento), inutilização (com o fim do serviço em AC, BA e
  SP) e contingência SVC (`tpEmis` 6 e 7). Feita nesta frente. **Fica para depois:** o evento de vinculação de
  pagamento (110300, NT 2026.006), a consulta de cadastro e o cancelamento por substituição (110112, só da NFC-e).
* Webservices da SEFAZ, parte 3 (feature `nfe_sefaz`): distribuição de DF-e (`NFeDistribuicaoDFe`, cursor de NSU sem pular nem
  repetir, lacunas por `consNSU`, espera de uma hora e 656) e manifestação do destinatário (210200, 210210, 210220 e
  210240), na biblioteca. Feita nesta frente. **Fica para depois:** a conferência do WSDL e do prazo da manifestação
  numa chamada real em homologação.
* DANFE (feature `danfe`): A4 retrato em PDF, várias folhas, situações e contingências, leiaute da Reforma Tributária.
  Feito nesta frente. **Fica para depois da próxima versão:** o DANFE paisagem, o DANFE Simplificado, as colunas de ICMS
  ST por item e o quadro do ISSQN com nota de verdade (hoje só testado com o grupo inserido à mão no XML: entra junto
  com o `ISSQN` e o `ISSQNtot` na montagem).
* NFC-e, base (features `nfe` e `nfe_sefaz`): montagem do modelo 65 com as regras do MOC e da NT 2026.002, QR Code das
  versões 2 e 3 (tabela de URL por UF com a fonte de cada linha), envio síncrono, consulta e cancelamento, contingência
  off-line (`tpEmis` 9) e a NF-e com `tpImp` 6 assinada com o QR Code. Feita nesta frente, com transporte de teste e um servidor de teste
  local: nenhum envio a uma SEFAZ real e nenhum CSC real.
* Faces, parte 1: aplicação (`rustnf-app`: configuração `[nfe]`, pasta de notas `nfe/`, numeração, emissão com recuperação, eventos, inutilização, EPEC, retomada dos pendentes e DANFE) e linha de comando (`rustnf nfe`). Feita nesta frente, com transporte de teste e um servidor de teste local: nenhuma NF-e real foi emitida e nenhuma SEFAZ real foi chamada.
* Faces, parte 2: API HTTP (`/nfe/`) e MCP da NF-e (11 ferramentas), sobre as mesmas funções da aplicação e no mesmo servidor. Feita nesta frente, com transporte de teste e um servidor de teste local: nenhuma NF-e real foi emitida, consultada nem cancelada pela API ou pelo MCP, nenhum certificado A1 real foi usado e nenhuma SEFAZ real foi chamada. Falta um cliente MCP de terceiros ler as ferramentas.
* Faces, parte 3: documentos recebidos e manifestação do destinatário na aplicação (pasta `nfe/recebidas` com o cursor de NSU), na linha de comando (`rustnf nfe recebidas`), na API HTTP e no MCP (4 ferramentas), sobre a distribuição de DF-e da biblioteca. Feita nesta frente, com transporte de teste e um servidor de teste local: nenhuma chamada ao Ambiente Nacional real e nenhum certificado A1 real. **Fica para depois:** interface de desktop dos recebidos, o DANFE de uma NF-e recebida pela linha de comando (`rustnf nfe danfe` lê o XML, mas não a pasta dos recebidos) e a leitura dos eventos de manifestação que a consulta da NF-e devolve para repor a situação de uma pasta nova.
* DANFC-e (feature `danfce`): leitura do modelo 65, conteúdo por divisão do Manual, PDF de bobina (80 e 58 mm) e ESC/POS. Feito
  nesta frente; no Manual 6.1 desde a 0.20.0 (bloco "TRIBUTOS MERAMENTE INFORMATIVOS" e "Valor a Pagar" pelo
  `vNFTot`); os tributos de cada item (facultativos) e o preço anunciado com os tributos (obrigatório quando incidem) desde a
  0.21.0, o preço anunciado informado só na biblioteca; sem ele, desde a 0.50.0 o cupom deriva o preço com os tributos do
  próprio XML e, quando a nota não deixa, sai com os do XML e um aviso em todas as faces. **Fica para depois:** o logotipo do emitente no cupom, o valor de tributos por item da Lei
  12.741/2012, o preço anunciado nas faces (o Caixa ainda não tem o preço de gôndola), os acréscimos e descontos por item (a critério da UF), a mensagem `xMsg` do retorno da autorização e
  perfis de impressora de fabricante.
* NFC-e, faces: **feitas a aplicação (`rustnf-app`), a linha de comando (`rustnf nfce`), a API HTTP (`/nfce/`) e o MCP (`*_nfce`)**:
  `[nfce]`, CSC no cofre (que só se guarda pela linha de comando), pasta `nfce/` de numeração própria, emissão normal e off-line,
  retomada, pendentes e fechamento do caixa, cancelamento com aviso de prazo e DANFC-e como arquivo. Feitas com transporte de teste
  e um servidor de teste local: nenhuma NFC-e real. A interface (o Caixa) foi feita depois, veja abaixo.
* Interface de desktop, **NFC-e**: o Caixa (venda pelo teclado, cupom como arquivo, contingência off-line, fechar o caixa), a seção NFC-e das
  Configurações com o CSC no cofre e a NFC-e na lista de Notas (detalhe, conferir, cancelar com o aviso do prazo, retomar). Testada
  com testes automáticos e a janela de teste do GPUI: nenhuma NFC-e real, nenhuma SEFAZ real, nenhum certificado real e nenhum
  CSC real pela interface. **Fica para as próximas entregas:** a via do estabelecimento da off-line e a impressão direta.
* Interface de desktop, **NF-e recebidas**: a opção Recebidas (compras) em Notas (lista com a situação da nota e a resposta da
  empresa, busca e filtro), buscar notas novas com a última busca e a espera do Ambiente Nacional, o detalhe do resumo e da nota
  completa (o mesmo da NF-e emitida, com DANFE), baixar com a ciência e responder à nota (confirmação, ciência, desconhecimento e
  operação não realizada, com o que o Ambiente Nacional recusaria visível antes de enviar). Testada com um Ambiente Nacional de
  mentira e a janela de teste do GPUI: nenhuma chamada real ao Ambiente Nacional e nenhum certificado real pela interface.
  **Não feito:** o prazo da resposta (a biblioteca não o confere e não há fonte no projeto: a tela só repete a recusa 596 do
  Ambiente Nacional).
* NFC-e, o que ficou sem fazer e por quê: o cancelamento por substituição (110112, NT 2018.004: a biblioteca não tem o
  evento nem o esquema dele no pacote PL_010h v1.03); a inutilização da NFC-e (o `inutNFe` da biblioteca é só do modelo 55);
  o prazo de cancelamento de **cada UF** (só o prazo nacional de 24 horas, MOC 7.00, Visão Geral, regra 2P12-14, tem fonte
  nas fontes oficiais do projeto); a retransmissão corrigida, com a mesma chave, da NFC-e off-line que a SEFAZ rejeitou.

Itens gerais:

1. Interface de desktop: telas para a consulta da DPS, a consulta e o registro de eventos e a atualização das situações
   (hoje só pela linha de comando, pela API e pelo MCP); e os casos de emissão fora do caso comum (tomador no exterior, intermediário, comércio exterior,
   obra, evento, locação, deduções, reembolsos, substituição, benefício municipal, suspensão, imunidade e destinatário
   diferente do tomador) seguem pela linha de comando. Faltam: assinatura de código (sem ela o Windows avisa no
   primeiro uso) e a versão de `rustnf-gui` para outros sistemas quando o GPUI tiver janela neles.
2. Cofre do sistema também no Linux e no macOS (hoje só o Windows); trava que reserve o número da DPS entre processos
   (hoje a trava protege a consistência dos arquivos, não a reserva do número; dentro do servidor, as emissões já
   entram uma por vez).
3. MCP: respostas em fluxo (SSE) e `subscriptions/listen`, se algum cliente precisar; autorização OAuth no lugar do
   Bearer fixo.
4. Trocar o `chrono` (sem mantenedor, RUSTSEC-2026-0543) por uma biblioteca de datas mantida e tirar o `ignore` do `deny.toml`.
5. Teste de ponta a ponta com TLS mútuo contra um servidor local de teste.
6. A cada versão nova do `gpui-kit`, rever os oito crates sem mantenedor que ele traz e que estão registrados no
   `deny.toml` (três deles só no lado Linux do GPUI, que a interface não compila).

**NFS-e, NT 009 em produção.** Pela notícia da SE/CGNFS-e atualizada em 07/12/2026 (veja `docs/FONTES.md`), os Releases 1, 2 e
3 entram em produção em 08/12/2026 em endpoints NOVOS da Sefin Nacional e do ADN (leiaute 1.02), que operam junto com os
atuais; os atuais (1.01) seguem com o leiaute da NT 004 até uma Nota Técnica futura marcar o fim deles, e a adequação sugerida
vai até 01/01/2027. O Release 4 (Simples Nacional) segue em desenvolvimento, sem data. O leiaute `nt009` já segue o esquema 1.02 da
produção restrita de 08/12/2026 (Releases 1 a 3); o padrão `auto` o usa na produção restrita e, em produção, fica no leiaute da
NT 004 (0.17.1). Os endpoints de produção do 1.02 saíram em 08/12/2026 (`https://sefin.nfse.gov.br/v2`; esquema e Anexo I
iguais aos da produção restrita, pelo SHA-256). O "ADN v2" da mesma data é a recepção dos municípios (`POST /DFe`); o ADN
do contribuinte, que o rustnf usa nas NFS-e recebidas e nos eventos, não tem versão 1.02 própria e segue em
`https://adn.nfse.gov.br/contribuintes`, igual ao da produção restrita (especificações lidas em 09/12/2026). Desde a 0.19.0, `[sefin] leiaute = "nt009"` leva a produção à Sefin
Nacional 1.02; depois da 0.19.0, cada nota da pasta de notas passa a ser consultada e cancelada no endpoint do leiaute em que foi emitida (lido do XML guardado). Falta:

* trocar o `auto` de produção para o 1.02 quando a Nota Técnica marcar o fim dos endpoints 1.01;
* o DANFSe especial dos subitens 99.02 a 99.05 (NT 008 v1.03, seção 3 e Anexo II; o DANFSe padrão já está na v2.1);
* NFS-e recebidas no programa para Windows: o "começar numa data" (`--desde`, já na linha de comando, na API e no MCP);
* o grupo de condomínios (subitem 99.05) no programa para Windows (a biblioteca já tem o grupo e as regras do Anexo I 1.02, com a E0927);
* o leitor de eventos com o representante do emitente (`emitRepres`), que a NFS-e já lê;
* o Release 4 (Simples Nacional, NT 009 item 2.4), em desenvolvimento e sem data em 29/12/2026, quando o esquema sair;
* a interface de desktop deixar fixar o leiaute (hoje ela usa sempre o `auto`; a biblioteca, a linha de comando, a API e o MCP
  aceitam `producao` e `nt009`).

**NFS-e recebidas pelo ADN (distribuição de DF-e do contribuinte)**, em fases. Consulta só o titular do certificado: o
que a API entrega com `cnpjConsulta` (ou `cpfConsulta`) igual ao documento do próprio certificado (as notas e os eventos em que ele figura como emitente, tomador ou
intermediário); procuração e outra raiz de CNPJ não entram.

* Biblioteca (feature `sefin`, módulo `nfse::adn`): feita nesta frente. `distribuir`, `sincronizar` e `sincronizar_gravando`,
  com o cursor que a aplicação persiste (último NSU, espera de uma hora, lacunas), o papel do titular em cada nota e o
  documento que não abre devolvido cru. Testada com transporte de teste: nenhuma chamada ao ADN real foi feita.
* Aplicação, linha de comando, API HTTP e MCP: feita nesta frente. Pasta `recebidas/` na pasta de notas (documentos e índice
  antes do cursor), cancelamento que vale mesmo antes da nota e que acompanha a nota da pasta de emitidas, aviso da
  numeração da DPS usada fora do programa, `rustnf recebidas`, as rotas `/recebidas` e as três ferramentas
  `*_nfse_recebidas`. Testada com transporte de teste: nenhuma chamada ao ADN real foi feita.
* Janela: feita nesta frente. Em Notas, "Serviços (recebidas)": a lista com o papel da empresa e a situação, buscar notas novas com a última busca e a espera de uma hora, o aviso da numeração com o botão que ajusta, o detalhe e o DANFSe. Só lê. Testada na janela de teste do GPUI com um ADN de teste: nenhuma chamada ao ADN real foi feita.
* Fora do que foi feito: nenhuma manifestação ou evento sobre as notas recebidas (esta entrega só lê) e a leitura de notas reais, que depende do teste real.

**Ideias anotadas (sem data):**

7. Parâmetros municipais pelas APIs de Parâmetros Municipais do sistema nacional: convênio do município, alíquota e regras de retenção do ISSQN, e os
   serviços parametrizados numa competência (a notícia do Release 2 lista os serviços novos). Serviriam para conferir a
   configuração antes de emitir e para preencher a alíquota; hoje o emissor informa tudo.
8. Dica de correção junto da recusa da Sefin, por código: a mensagem oficial continua, e o rustnf acrescenta o que mudar
   (por exemplo, o E0014 quando a série e o número já foram usados em outro emissor). Cada dica com a fonte.
9. Resposta HTTP 429 (limite de requisições) da Sefin com `Retry-After`: guardar a nota como pendente e só reenviar depois do
   tempo pedido. Falta fonte oficial do limite e do cabeçalho.
10. Calendário fiscal no CI: um aviso automático (issue) antes de cada data de vigência que o código conhece e das trocas de
    leiaute anunciadas, para nenhuma virada passar despercebida.
11. Sonda de alcance das SEFAZ e da Sefin sem certificado (DNS e TLS), para conferir a tabela de endereços antes do teste real.
12. Certificado instalado no Windows (Schannel), como opção ao lado do arquivo `.pfx`: muita gente já guarda o A1 no
    repositório de certificados do Windows e prefere escolher por ali. O cliente HTTPS padrão continua o OpenSSL embutido,
    com a chave só na memória. No Schannel a chave precisa estar no repositório de chaves do Windows (ele não aceita chave
    só em memória): para o certificado que já está instalado, nada muda; para o `.pfx` importado só para a conexão, a
    importação tem de ser apagada ao terminar, e o que sobra se o programa cair tem de ser limpo na abertura seguinte.
    A renegociação TLS 1.2 que a Sefin e algumas SEFAZ pedem é feita pelo próprio Schannel.
13. Um agente de IA emitindo pelo MCP em palavras de quem usa ("emita a nota de serviço do cliente Y"). O servidor MCP já
    emite, consulta e cancela NFS-e, NF-e e NFC-e com os dados no pedido; falta, nesta ordem:
    * ~~cadastro de clientes (tomador e destinatário) e de serviços, para o agente dizer "cliente Y" ou "serviço Z" e o
      programa completar o resto; importação desses cadastros de CSV ou JSON (o agente que tem os dados num banco os lê
      pelas ferramentas dele e os passa; o programa não acessa banco de terceiros)~~ **feito** (veja o README, "Cadastros de
      clientes e de serviços"): clientes e serviços na pasta de notas, `rustnf clientes` e `rustnf servicos`, as rotas
      `/clientes` e `/servicos`, as dez ferramentas do MCP e o pedido por `cliente` e `servico` na NFS-e e por `cliente` na
      NF-e e na NFC-e. O cadastro de produtos (mercadoria) da NF-e e da NFC-e também está **feito** na linha de comando, na
      API e no MCP (`rustnf produtos`, `/produtos`, `"produto"` em cada item; os códigos e as alíquotas do produto, nunca
      os valores de imposto), e o programa para Windows usa o MESMO cadastro (a tela Produtos, a Nova NF-e e o Caixa; o arquivo antigo dele
      passa sozinho na primeira leitura); falta importar e exportar produtos pelo programa para Windows;
    * ~~confirmação humana antes de qualquer efeito fiscal em produção: o agente pede, o programa devolve a prévia (quem,
      quanto, tributos) e só emite depois da confirmação de uma pessoa~~ **feito** (veja o README, "Agente de IA com
      confirmação humana"): o token de preparar cria um pedido aguardando (`<pasta>/aguardando/`), devolve a prévia e o `id`, e
      só uma pessoa confirma ou recusa, por `rustnf aguardando`, pela API HTTP com o token de emitir ou pelo programa para Windows (a tela
      "Pedidos do assistente", com o número dos que esperam no menu e no Início, a prévia, o diálogo de confirmação, a recusa com
      motivo, a segunda pergunta para quem passa do limite e o registro do mês); nenhuma ferramenta MCP confirma. O programa para Windows dos
      cadastros também está **feita** (a tela "Clientes e serviços" e o "Escolher cliente/serviço" na Nova nota e na Nova NF-e).
      Falta a autenticação OAuth (item 3) e importar e exportar produtos pelo programa para Windows;
    * ~~limites e permissões: valor máximo por nota e por dia, e ferramentas só de leitura separadas das que emitem~~ **feito**:
      três perfis de token (`leitura`, `preparar`, `emitir`), a classe de cada ferramenta e rota, e `[limites]` (valor por nota,
      valor e quantidade no dia, com as canceladas contando);
    * ~~registro de quem pediu (qual agente, quando, o quê)~~ **feito**: `<pasta>/trilha/AAAA-MM.jsonl`, `rustnf trilha` e
      `GET /trilha`; o solicitante é o que o chamador declarou;
    * ~~o transporte local (stdio) que os clientes MCP de desktop usam~~ **feito** (veja o README, "Cliente de desktop (stdio)"):
      `rustnf mcp`, com o perfil escolhido na linha de comando (`preparar` por padrão) e as duas revisões do protocolo;
    * ~~teste com clientes MCP de terceiros~~ **feito** para o MCP Inspector em modo CLI e o SDK oficial de Python, em stdio e
      em HTTP (tabela "Clientes testados" no README); falta testar os aplicativos de desktop que trazem o cliente embutido;
    * autorização OAuth (item 3).

**App do celular (Nota no Bolso)**, para quem emite pelo telefone, nesta ordem:

* ~~município pelo nome, código de serviço por palavra e máscaras~~ **feito**: "Procurar o município pelo nome",
  "Procurar o código pelo tipo de serviço", o nome da cidade e a descrição oficial embaixo do código, e máscara de CNPJ,
  CPF, código e valor;
* ~~cancelar e substituir a nota pelo celular~~ **feito**: em Notas emitidas, "Cancelar a nota" (motivo e
  justificativa; sem resposta da Receita, "Conferir o cancelamento") e "Corrigir", que emite a nota substituta com os
  dados da antiga para editar e o motivo da substituição; a antiga sai das que valem quando a substituta é autorizada;
  falta a prova com uma nota de verdade na produção restrita;
* ~~controle do limite do MEI~~ **feito**: na tela inicial, o faturamento do ano (pela competência das notas que valem
  neste aparelho) contra o teto da LC 123/2006, art. 18-A, com os valores da LC 238/2026 para 2027 e 2028, e o aviso
  perto do teto e acima dele (até 20% e mais de 20%);
* ~~"Repetir esta nota"~~ **feito** ("Nova nota com estes dados"); ~~o cliente de todo mês, com lembrete~~ **feito**
  ("Notas de todo mês": o aviso no dia, no próximo dia útil sem sair do mês, abre a nota preenchida para revisar);
* ~~o pacote do mês para o contador~~ **feito**: em Notas emitidas, escolher o mês e enviar o ZIP (XML, eventos e
  lista) pelo app que a pessoa quiser;
* celular e computador com a mesma pasta de notas, sincronizada por uma pasta do próprio usuário (Drive, OneDrive), sem
  servidor do projeto (antes, a numeração precisa valer entre os dois: hoje só UM aparelho pode emitir numa pasta assim);
* a nota descrita em texto livre ("corte de cabelo 50 reais para Ana"), interpretada no próprio aparelho, sempre com a
  revisão antes de emitir.

## Fora da v1

* Rotas municipais do ADN (distribuição de DF-e para o município) e a consulta de outro contribuinte, por procuração ou por
  outra raiz de CNPJ: o cliente consulta só o titular do certificado (os parâmetros municipais estão nas ideias, item 7);
* NFS-e municipal (ABRASF) e CT-e; o cálculo do IBS/CBS de
  mercadoria entra com a montagem do modelo 55;
* assinatura ICP de PDF;
* apuração por período e DARF de CBS/IBS;
* cofre de certificados de vários clientes, contas, planos e login (o binário é de uso próprio, no servidor do usuário;
  o cofre do sistema guarda só a senha do certificado de quem usa).

## Fora do rumo (não entra em versão nenhuma)

O rustnf é o emissor fiscal; os cadastros só preenchem a nota (veja "O que o rustnf não é" no README). Pedido de
funcionalidade que leve para a gestão da empresa é recusado com esta lista:

* estoque, saldo e movimentação de mercadoria;
* custo, margem, tabelas de preço e promoções;
* fornecedor, categoria, grupo, foto e variação de produto;
* contas a pagar e a receber, boleto, financeiro e comissão;
* cálculo da base e do valor do ICMS, do PIS e da COFINS pela regra de cada empresa (o pedido traz; a montagem confere).
