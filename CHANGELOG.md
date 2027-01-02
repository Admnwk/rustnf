# Changelog

## 0.69.0 - 2027-01-02

### Empresa com CNPJ alfanumérico

* **NF-e e NFC-e de empresa com letras no CNPJ** agora saem. Antes o programa parava antes do envio, com "chave de acesso inválida", no programa para Windows, na linha de comando, na API e no MCP.
  Consultar, corrigir, cancelar, imprimir, retomar, exportar e refazer a lista também aceitam a chave com letras. A NFS-e já aceitava.
* **Rejeição 539 (o número já foi usado por outra nota).** O programa lê a chave com letras que a SEFAZ manda e diz qual é a outra nota.
* **Busca nas listas de notas.** O CNPJ com letras e a chave colada acham a nota, e uma empresa com os mesmos algarismos e outras letras não aparece no lugar. O CNPJ junto com o nome ou com o número da nota também acha:
  antes os dois juntos eram lidos como chave, e a lista voltava vazia.
* **Compra governamental (`refDFeAnt`).** A chave do documento anterior aceita as letras.

### NFS-e para cliente do exterior (linha de comando, API e MCP)

* **Grupo do comércio exterior que falta.** Com o cliente, o intermediário ou a prestação fora do país, ou com o ISSQN de exportação, o programa pede `servico.comercio_exterior` antes do envio. Antes a Sefin recusava a nota (E0330 e E0331).
* **Campo que não pode ir com zero.** `modo`, `mec_prestador`, `mec_tomador` e `mov_temp_bens` sem valor são recusados aqui, com o valor a informar (E0333, E0341, E0343 e E0345). Antes iam com zero, e a Sefin recusava.
* **Declaração de importação ou de exportação** (`num_di` e `num_re`) conferida com `mov_temp_bens` também no leiaute de produção (E0352, E0354 e E0356).

### NFS-e logo depois da meia-noite

* **Nota com a data de hoje no primeiro minuto do dia.** A folga do relógio punha a emissão em ontem, e o programa recusava a nota por a competência ser posterior (E0015). Com folga maior, a espera era maior, até 1 hora.
* **Empresa no fuso de outro estado.** No programa para Windows e no celular, a data da nota é a do município da empresa, como já era na linha de comando e na API. Antes era a de Brasília: no Acre, a nota das 23h30 de
  31/12 saía com a competência de janeiro.

## 0.68.0 - 2027-01-01

### Trocar de empresa, de pasta ou de cliente no meio (programa para Windows)

* **Produto novo no Caixa.** Se a empresa ou a pasta de notas muda enquanto ele é gravado, ele fica no cadastro de onde saiu e não entra no cupom da outra. O formulário aberto fecha, e um aviso diz o que não foi guardado.
* **Aviso da última venda no Caixa.** A nota que esperava a SEFAZ e foi recusada, cancelada ou saiu da lista deixa de aparecer como "transmita até". O aviso diz o que houve e o que fazer.
  Ela é procurada na pasta em que a venda saiu, mesmo depois de trocar de empresa ou de pasta; se a pasta não se lê ou está fora do ar, a tela diz isso.
* **Troca de empresa com um cadastro em gravação.** Em Produtos, Clientes e Serviços, a tela não diz mais que se perdeu o que foi guardado, e o aviso do que se perdeu de verdade não some sozinho.
  O produto apagado sai da lista mesmo quando ela não pode ser relida.
* **Leitura lenta da empresa de antes.** No Caixa e na Nova NF-e, os produtos, o regime e o próximo número lidos de uma pasta que demora não entram mais na tela da empresa escolhida depois.
  A venda a corrigir também não passa de uma empresa para a outra, e "Abrir o cupom" e "Salvar para a impressora" procuram a nota na pasta em que a venda saiu, ou na nova, se você levou as notas para lá.
* **Apagar um produto, cliente ou serviço** e trocar de pasta logo em seguida: a tela diz de qual cadastro ele saiu e não fecha o de mesmo nome da outra empresa.
* **Produtos novos da nota autorizada** que não entraram no cadastro, ou que ficaram no da pasta de antes: a tela avisa.
* **Senha do certificado.** Guardar a senha e testar o certificado ou a conexão esperam um pelo outro: o resultado do teste não se perde.
* **Nova NF-e: uso próprio ou revenda e inscrição estadual** que vieram da nota anterior de um cliente saem quando o documento muda, mesmo com o nome e o endereço digitados por você.
* **Importar clientes e serviços.** Só vale a conferência do arquivo, da opção "substituir" e da pasta que estão na tela. Antes, a resposta que chegava atrasada podia liberar a importação do arquivo anterior.
* **Testar o certificado, a conexão ou a SEFAZ.** Mudar a senha durante o teste também invalida o resultado, e a tela pede para conferir de novo. No primeiro uso, o passo do certificado não segue com um arquivo ou uma senha que ninguém conferiu.

### Cadastros e configuração (programa para Windows)

* **Telefone com o código do país** (`5511988887777`) vai inteiro para a nota. Antes ele era cortado e virava o telefone de outra pessoa. Dois telefones no mesmo campo são recusados.
* **Produtos.** O que você continua digitando enquanto o produto é guardado não se perde quando a lista não pode ser relida. O aviso da leitura não esconde mais o do produto que não foi guardado.
* **Produto do arquivo antigo** cujo código já é de outro produto do cadastro: a tela diz qual ficou de fora.
* **NF-e com peso ou espécie e sem a quantidade de volumes:** a tela pede a quantidade. Antes o peso e a espécie ficavam fora da nota sem aviso.
* **Regime do PIS e da COFINS** não fica gravado quando a empresa volta ao Simples Nacional.
* **Configuração alterada por outro programa:** o arquivo relido só vale quando a tela o aceita.
* **Desistir de uma nota de serviço sem resposta:** o aviso manda conferir em Notas antes de emitir de novo.
* **Pedidos do assistente:** com outro pedido a caminho, "Confirmar mesmo assim" fica desligado.

### Notas da pasta e Stripe

* **Venda da Stripe com a pasta de notas ocupada ou fora do ar por um instante.** O servidor responde 503, e a Stripe repete o aviso. Antes ele respondia 200, e a venda esperava alguém resolver à mão.
* **NF-e cancelada por outro programa.** Refazer a lista (`reindexar`) com a lista perdida não a mostra mais como autorizada. Se não há como saber, a linha de comando avisa.

## 0.67.0 - 2027-01-01

### A lista de notas que some ou estraga no meio de um envio

* **Cancelamento, carta de correção e inutilização** registrados enquanto a lista da pasta (`indice.json`) sumiu ou estragou ficam guardados ao lado da nota.
  Refazer a lista (`reindexar`) os encontra. Antes a nota cancelada voltava como autorizada.
* **Nota autorizada** nessa mesma situação também fica guardada, na NFS-e e na NF-e.
* **Pasta usada por uma versão mais nova do programa.** A lista dela não passa mais por estragada, e não é refeita nem regravada por esta versão. Vale também para a lista das notas recebidas.
* **Nota substituída** que chega à pasta depois da substituta já entra como substituída.

### Emitir com outro rascunho na pasta (programa para Windows)

* Emitir a NF-e ou a venda do Caixa não passa mais por cima do rascunho de outra venda que a pasta tem. Nada é enviado, e a tela pede para escolher antes: "Ficar com o da tela" ou "Abrir o da pasta".
  Na contingência de uma nota já enviada, a tela avisa, e o segundo clique emite.

### Exportar a lista (programa para Windows)

* **Pasta de destino que falha por um instante** não faz mais a lista nova trocar a `notas.csv` que já estava lá.
* **Nota que não diz se é de teste** (XML ilegível ou sem o ambiente) é contada no aviso da exportação, para você conferir antes de mandar ao contador.

### Linha de comando, API e agente

* **Pedido confirmado que não fechou.** Se a pasta para de gravar com a nota no ar, a resposta da Sefin ou da SEFAZ aparece junto com o aviso de que o pedido ficou aberto. Antes só o erro da pasta aparecia. O programa para Windows diz qual pedido ficou aberto.
* **Cancelamento de NFS-e recusado:** se a Sefin não responde se a nota já estava cancelada, a mensagem manda conferir antes de pedir de novo. Vale também no programa para Windows, que dizia "a nota continua valendo", e no celular.
* **Chave de idempotência que não grava:** se o pedido criado também não pôde ser retirado, o erro diz qual ficou à espera.
* **Notas recebidas:** o documento que chegou e não abriu não atrasa mais os outros, e o que a SEFAZ não tem mais deixa de ser pedido na terceira resposta (`ilegiveis_sem_volta` no cursor). A espera gravada com o relógio do computador adiantado não aparece mais no cursor.
* **Lista das faixas inutilizadas:** `depois_de` é recusado com a explicação. Para a página seguinte, use `pular`.

## 0.66.0 - 2027-01-01

### O rascunho da nota, da NF-e e do Caixa (programa para Windows)

* **Pasta de notas que já tem outro rascunho.** O que está na tela não passa mais por cima dele quando você continua digitando. A tela avisa e mostra dois botões: "Ficar com o da tela" e "Abrir o da pasta".
  Vale também para o que se digita antes de a pasta terminar de ser lida, e para a mesma nota alterada em outra janela. Emitir a NF-e ou a venda do Caixa continua gravando a que está na tela.
* **Esvaziar a tela campo por campo** abre o outro rascunho que a pasta tem, como o botão "Limpar" já fazia. Os dois deixam na pasta a versão da mesma nota que outra janela gravou e você ainda não viu.
* **Pasta de rede que falha por um instante** não faz mais o programa achar que não há rascunho.
* **NF-e com número já usado:** ao voltar à venda e reabrir o programa, ele não avisa mais que a nota pode ter saído.

### Vendas da Stripe

* **"Já resolvi" com a nota saindo.** Se o aviso da Stripe está emitindo aquela venda, o "Já resolvi" espera e pede para conferir, e o aviso que chega enquanto você a resolve não emite nem a devolve para a lista. Antes podiam sair duas notas.
* **Venda já emitida** não volta para a lista quando o pedido antigo dela vence no mesmo instante.
* **A lista de vendas** não falha mais inteira quando uma venda é resolvida enquanto ela é lida (erro "Acesso negado" do Windows).
* **Arquivo estragado** de uma venda à espera de confirmação aparece na lista. Antes a venda paga podia sumir sem aviso.

### Celular

* **Tocar no aviso de uma nota mensal** não fecha mais o que você estava preenchendo em outra nota mensal ou em um cancelamento: ele abre quando você terminar.
* **Limite do MEI:** se a conta não pode ser feita, a tela inicial diz por quê, em vez de esconder o cartão.
* **Troca de CNPJ:** se as notas da empresa de antes não puderem ser lidas na hora, a troca não acontece. Antes as duas empresas passavam a dividir a mesma lista e a mesma numeração.
* **Sem internet:** a nota que nem saiu do aparelho não conta mais como nota a conferir no pacote do mês.

## 0.65.0 - 2027-01-01

### O rascunho da nota, da NF-e e do Caixa (programa para Windows)

* **Fechar o programa com a pasta de notas sem gravar** (rede caída, disco cheio) pergunta antes e diz qual rascunho se perde. Antes fechava calado, e o que estava digitado sumia.
* **O que você apagou não volta.** Tirar os itens, limpar a nota ou vender, e fechar o programa ou trocar de empresa logo em seguida, deixava o rascunho de antes na pasta, e ele reaparecia.
  O mesmo quando outro programa (antivírus, backup) segurava o arquivo do rascunho da NF-e ou do Caixa.
* **Trocar só a pasta de notas** leva para a nova o que está aberto na tela. Se a pasta nova já tem outro rascunho, a mudança de pasta não o apaga e a tela avisa.
  Se você continuar a nota que está na tela (mudar um campo ou emitir), ela pode passar por cima dele.
* **Fechar com um envio em andamento** guarda antes o que você digitou nas outras telas, e o aviso cita o cadastro que está aberto.
* **Pasta de rede que não responde** não congela mais o programa ao fechar ou trocar de empresa: depois de 3 segundos a tela pergunta o que fazer.
* **"Usar como modelo":** o aviso do que não veio da nota original continua depois de fechar e abrir o programa.

## 0.64.0 - 2027-01-01

### Nota errada, em dobro ou pela empresa errada

* **Troca de empresa quando a pasta não grava.** Se o rascunho da nota, da venda ou do cupom aberto não pode ser guardado na pasta da empresa de antes, a troca espera, nada é enviado,
  e a tela pergunta: guardar de novo e trocar, ou descartar. Antes, o que era de uma empresa ficava na tela da outra e podia sair por ela.
* **Cancelar, corrigir, inutilizar, manifestar e conferir** seguem com a empresa em que foram abertos, também com a senha do certificado pedida no meio.
* **Pedidos à espera de confirmação:** trocar de empresa com uma confirmação em andamento não a leva para a outra, e a tela diz como ela terminou.
* **"Usar como modelo" logo depois de trocar de empresa** pergunta antes de passar por cima do rascunho que a empresa nova já tinha.
* **Caixa:** o clique duplo na forma de pagamento não lança mais o que falta como pago, e em tirar um pagamento tira um só.
* **Nota encontrada depois de uma resposta que não chegou:** a comparação agora olha todos os dados da nota (ISS, descontos, retenções, NBS, IBS e CBS, local, obra, evento e os demais).
* **Duas vendas confirmadas pelo agente ou pela Stripe,** cada uma com a sua chave de idempotência: a segunda não toma mais o número da primeira que ficou sem resposta.
* **Nota substituída** sai da lista como substituída também quando emitida pela linha de comando, pela API e pelo programa para Windows, e refazer a lista não a traz mais de volta como válida.
* `rustnf nfe reindexar` avisa quando não conseguiu ler quais notas em contingência tinham sido substituídas.
* **Celular:** a troca de CNPJ é recusada se houver nota sem resposta em qualquer dos dois ambientes, e a mensagem diz em qual.

## 0.63.0 - 2026-12-31

### Valores digitados

* **O ponto nos valores.** "12.50" virava R$ 1.250,00 em vários campos, e a quantidade "1.500" virava 1,5. Agora vale o que está escrito, e a quantidade que pode ser lida de dois
  jeitos pede para escrever de outro.
* **Celular:** "1,000" era lido como 1,00. Agora o aplicativo pede para corrigir.
* Corrigir um dígito no meio de um campo com máscara não manda mais o cursor para o fim.

### Nota repetida, perdida ou da empresa errada

* **Resposta que não chega.** A nota encontrada depois é comparada com o formulário (descrição, retenção e alíquota também). Se for diferente, a tela diz o que mudou.
* **Vendas da Stripe.** A venda resolvida à mão não sai de novo quando o aviso se repete, e um aviso estragado não esconde os outros. O pedido à espera que vence ou falha
  devolve a venda paga à lista.
* **Duas vendas iguais pela API,** cada uma com a sua chave de idempotência: a segunda não toma mais o número da primeira que ficou sem resposta. Para repetir a mesma venda, mande a mesma chave: outra chave é outra venda.
* **Nota igual a outra** (mesmo cliente, valor e competência) é avisada na confirmação, no computador e no celular.
* **A lista de notas (`indice.json`) que sumiu** com notas na pasta para a emissão e diz como refazê-la, em vez de começar uma lista vazia. No celular, o aplicativo a refaz
  sozinho.
* **Troca de empresa com algo aberto.** Cupom, rascunho e tentativa sem resposta ficam na empresa em que nasceram, e o cadastro que estava aberto
  fecha com aviso. No celular, cada CNPJ tem a sua pasta de notas; as empresas que já dividiam a mesma continuam nela, e corrigir um CNPJ sem nota emitida mantém a numeração.
* **Senha do certificado aberta na troca de empresa** (NFS-e, NF-e e Caixa): a nota sai pela empresa que você conferiu.
* **Refazer a lista** não esquece mais as notas em contingência que foram substituídas.
* **Pedidos à espera de confirmação:** a senha confirma o pedido que você abriu, mesmo que a lista ande.
* **Clique duplo** em tirar ou incluir produto vale por um.
* **Caixa:** o segundo Enter depois de um valor em dinheiro não lança mais o que falta como se o cliente tivesse dado.
* **Celular:** a nota é guardada antes do envio, e a que não saiu por falta de internet não fica como pendente.

### O que você preencheu

* Fechar a janela ou trocar de tela com um cadastro ou as Configurações por guardar pergunta antes, e fechar com uma nota em envio também. A nota que você está preenchendo fica no
  rascunho; se a pasta não grava, a tela avisa. No celular, voltar com uma nota preenchida pergunta antes.
* Trocar o CPF ou o CNPJ não deixa mais o nome e o endereço do cliente anterior na nota.
* Importar a planilha com "substituir" mantém os campos que ela não tem. Se ela muda a cidade, a rua e o CEP antigos saem.
* "Usar como modelo" diz o que não veio da nota original: ISS retido, descontos e tributos federais.

### Datas

* A competência de outro mês é avisada antes de emitir, e a janela aberta na virada do mês ou do ano usa a data de hoje.
* Relógio do computador adiantado não prende mais a busca de notas recebidas por meses.

### Regra fiscal

* **PIS e COFINS na NF-e e no cupom do regime normal, feitos no programa para Windows,** deixam de ser destacados quando começa a cobrança da CBS (hoje, 01/03/2027).
* **Simples acima do sublimite (CRT 2):** o PIS e a COFINS seguem no DAS (CST 49). A tela os destacava como no regime normal.
  Se um produto do cadastro tem o CST 01 ou 02, escolha o regime em Configurações, seção NF-e: o campo não aparecia nesse caso, e o Caixa não deixava vender.
* **CNPJ com letras** busca, baixa e manifesta as NF-e recebidas.
* **MEI aberto neste ano (celular):** diga o mês, e o limite mostrado é o proporcional.

### Pasta e servidor

* Pasta com muitas notas: o índice não para mais de abrir ao passar de 64 MB, as recebidas abrem mais rápido e o pacote do mês não relê as notas anteriores a ele.
* A lista de notas emitidas gravada por uma versão mais nova é recusada, em vez de perder campos.
* A senha do certificado digitada na busca de notas de serviço recebidas vale só para aquela busca, como a tela já dizia. Para não digitar de novo, guarde-a nas Configurações.
* As Configurações avisam quando a pasta de notas está dentro de uma pasta de nuvem (OneDrive e parecidas).
* **API e MCP:** `depois_de` na lista de notas começa a página depois da nota dessa chave. Uma emissão entre duas páginas não repete nenhuma.
* **Servidor:** atualizar a situação das notas não segura mais as emissões. O token de leitura não escolhe mais desde quando as recebidas são buscadas (403).
* `rustnf nfce emitir --danfce`: se o PDF não grava, a resposta mostra a nota emitida e o comando que refaz o cupom.

## 0.62.3 - 2026-12-30

* **Pasta de notas em rede, pendrive ou HD externo que some por um instante.** O programa entendia "pasta nova": a lista de NF-e e de NFC-e podia ser regravada só
  com a nota do momento, e uma venda repetida com a mesma chave de idempotência podia sair em duas notas. Agora ele confere se a pasta responde antes de aceitar que
  um arquivo não existe. Se ela não responde, a operação para com aviso e nada se perde. Vale também para a numeração, a NFS-e, as notas recebidas,
  os cadastros de clientes e produtos, o limite diário e as vendas da Stripe sem nota. Se a sua lista encurtou sem motivo, `rustnf nfe notas reindexar` (ou `rustnf notas reindexar`, na NFS-e) a recupera
  dos XML guardados.
* **NF-e em contingência (EPEC) transmitida e a pasta não gravou:** o Retomar não dizia que a SEFAZ autorizou. Agora diz, com o protocolo.
* **Inutilização:** com o disco cheio, o programa podia dizer que a faixa não ficou na pasta quando ela tinha ficado.
* **Arquivo que existe e não se lê (preso pelo antivírus, pasta fora do ar) agora é erro, e não "não existe".** Exportar, o pacote do mês, refazer o índice, o faturamento
  do MEI e a nota do mês pela competência podiam sair menores, sem aviso. Consultar, cancelar ou corrigir com o índice ilegível dizia que "a nota não está na pasta".
  Quem informa o protocolo ou a sequência continua podendo cancelar ou corrigir assim mesmo.
* **Baixar nota recebida com ciência:** se a pasta falha depois da ciência registrada, a tela diz isso, em vez de dizer que a nota não veio.
* **JSON:** a baixa de nota recebida ganhou o campo `pasta_nao_lida`.

## 0.62.2 - 2026-12-30

* **Emitente do Rio Grande do Sul sem inscrição estadual: a NF-e vai à SEFAZ-RS.** A NT 2026.007 v1.12 diz isso numa nota, e a homologação confirmou em
  30/12/2026: a SVRS recusou a nota (410), e a SEFAZ-RS a autorizou e a cancelou. Se a SEFAZ-RS recusar pelo endereço (166, 188 ou 410), o rustnf manda a mesma
  nota uma vez à SVRS. Sem resposta, ele não troca de endereço.
* **A nota se procura onde foi autorizada.** Quem emitiu sem inscrição estadual e depois a tirou consultava, corrigia e cancelava a nota antiga na SEFAZ da UF,
  que podia dizer que ela não tinha chegado. Agora vale a inscrição que está na nota da pasta, e não a da configuração. A nota de um fornecedor também não segue mais a
  situação da empresa.
* **Status da SEFAZ para quem não tem inscrição estadual:** a SVRS autoriza a nota de outra UF, mas não informa o status para ela (410). O programa dizia que o
  serviço estava fora e sugeria a contingência. Agora diz que isso não impede o envio. No JSON, `status` = `nao_informado`.
* **`[nfe.urls]` com endereço oficial** não desvia mais os eventos do Ambiente Nacional, a SVC nem os eventos da SVRS. O de um servidor de teste segue valendo para tudo.
* **Biblioteca:** `ClienteSefaz::lembrar_a_nota` e `lembrar_a_ie`; `SituacaoServico::NaoInformado`.

## 0.62.1 - 2026-12-30

* **Nota de um ambiente com a configuração no outro.** Quem emitiu em produção, voltou para a homologação e consultava a nota ouvia "a nota não chegou, pode
  reenviar", porque a pergunta ia para a SEFAZ errada. Cancelar e corrigir davam "chave inexistente". Agora o rustnf recusa antes do envio e diz de que ambiente
  a nota é. Vale para consultar, cancelar, corrigir e registrar a entrega (NF-e e NFC-e), e para tudo que se pede de uma NFS-e pela chave, inclusive
  a conferência em lote e o histórico do programa para Windows. A nota que não está na pasta de notas segue como antes.
* **Programa para Windows:** o cancelamento que ficou sem resposta segue em aberto quando a conferência não pôde ser feita (o certificado que não abre, a nota do
  outro ambiente) ou quando a nova tentativa nem chega a sair. Antes a tela fechava a pergunta como se ele não tivesse saído. Vale também para a carta de
  correção, a inutilização, a entrega e a resposta às notas recebidas.
* **Notas recebidas:** a manifestação que a SEFAZ registrou e a pasta não conseguiu gravar volta com o protocolo e um aviso. Antes voltava como erro, e a
  pessoa podia pedir de novo.
* **Contingência (EPEC) registrada que a pasta não conseguiu gravar:** a tela e o Retomar dizem que o EPEC existe, por que a pasta não gravou e o que fazer com a
  nota. Antes a tela mostrava sucesso sem aviso, e o Retomar dizia que a nota seguia como estava.
* **Programa para Windows: o Retomar só diz que o número está livre quando a SEFAZ recusou a nota.** Com a pasta de notas ilegível, ou a nota trocada por outra,
  a tela mandava enviar de novo, e a mesma venda podia sair em duas notas. Agora a nota segue em aberto, e a tela diz o que houve.
* **Programa para Windows: a NF-e da mesma venda não sai duas vezes se a janela fechar no meio do envio.** A venda ganha uma identidade, gravada no
  rascunho antes de a nota ir à SEFAZ, como o Caixa já fazia: a janela reaberta avisa, e o novo envio é recusado dizendo qual nota já saiu.
* **NF-e e NFC-e recusadas que a pasta de notas não conseguiu gravar** (disco cheio, arquivo preso): a tela mandava emitir de novo com a nota ainda na
  pasta. Agora ela manda usar o Retomar antes.
* **Número inutilizado (206) ou já usado em outra nota:** a resposta não diz mais que ele continua livre, e a nota seguinte sai com o próximo número.
* **Consulta da NFS-e pela DPS:** se a Sefin não a acha e a nota da pasta é do outro ambiente, a resposta diz isso.
* **NFS-e com a chave colada com espaços ou pontos:** o cancelamento era registrado, mas a nota da pasta não era marcada.
* A 0.62.0 não teve os programas publicados: o que ela traz, abaixo, sai nesta versão.

## 0.62.0 - 2026-12-30

* **Devolução de compra: o IBS/CBS do item segue o regime do fornecedor, e não o de quem devolve.** A NT 2026.005 (seção 2.4) manda o item da devolução repetir o
  da nota de compra, em produção desde 14/12/2026. O rustnf usava o regime do emitente e recusava a devolução certa em dois casos: a empresa do regime normal
  que devolve compra feita do Simples, e a empresa do Simples ou o MEI que devolve compra feita do regime normal.
* **Campo novo no pedido em JSON, `itens[].fornecimento`:** `crt`, `tp_regime_ibscbs` e `emissao` da nota de compra, como estão no XML dela. Vale na devolução
  (`fin_nfe` 4), na nota de crédito 03 e 06 e na de débito 09. A nota do Simples de antes de 14/12/2026 se devolve como saiu, com o `gIBSCBS`. A `emissao` tem de
  ser do mês que a chave referenciada diz.
* **Aviso novo, `devolucao_sem_fornecimento`:** sem o campo, a nota sai como antes, com o regime de quem devolve, e agora avisa. Avisa também na venda própria que
  volta, quando ela é de um ano anterior (no Simples, de outro semestre) ou de antes da tabela do Simples: o regime da empresa pode ter mudado.
* **Aviso `sem_ibscbs`:** sai também na devolução feita pelo Simples ou pelo MEI de compra do regime normal de 2027 em diante, se o item vai sem o grupo.
* **Emitente do Rio Grande do Sul sem inscrição estadual:** a NT 2026.007 v1.12 manda usar a SEFAZ-RS numa nota e exige a SVRS nas regras de rejeição (166 e
  188). O rustnf segue as regras, e o README diz como trocar os endereços.
* **Biblioteca:** `Item` tem o campo `fornecimento`, e `TipoAviso` tem `DevolucaoSemFornecimento`. Quem monta o `Item` sem `..Default::default()` acrescenta o campo.

## 0.61.2 - 2026-12-29

* **NF-e e NFC-e pelo pedido em JSON (linha de comando, API, MCP e biblioteca): o campo na forma errada não some mais calado.** `refs_nfe` com a chave
  solta, em vez de numa lista, montava a nota sem a referência. O mesmo valia para `pagamentos`, `cobr.dup`, `rastro`, `transp.vol`, `lacres`, `dfe_ref`,
  `dfe_refs` e para qualquer texto que viesse como lista, objeto ou `true`. Agora o pedido é recusado com o caminho do campo (`itens[1].rastro`).
  O `emit` e o `emit.endereco` que não são objeto também: eles davam lugar aos da configuração, sem aviso.
* **DIFAL pelo pedido em JSON:** o `fcp` em número (`2`, sem aspas) virava 0, e a `vbc_uf_dest` em texto era ignorada; o imposto do destino saía menor, sem
  aviso. O `fcp` agora vale nas duas formas, e a base em texto é recusada: ela vai em centavos, sem aspas. Se você manda `icms_uf_dest` assim, confira as notas já emitidas.
* **Código que o leiaute não tem é recusado antes do envio, com o nome do campo:** `tp_nf`, `tp_amb`, `fin_nfe`, `id_dest`, `tp_imp`, `ind_final`,
  `ind_pres`, `proc_emi`, `mod_bc`, `ind_pag` e o país do emitente. Antes a SEFAZ recusava o arquivo inteiro sem dizer qual era.
* **`cartao` sem `tp_integra` é recusado.** Ele ia para a SEFAZ com o código 0, que não existe. Informe 1 (maquininha ligada ao programa) ou 2.
* **O que pode mudar para você:** um pedido que passava com um desses campos errado agora volta com erro. A nota já saía sem ele, ou era recusada.

## 0.61.1 - 2026-12-28

* **A partir de 01/01/2027, o IBS e a CBS saem com as alíquotas reais: 0,05% + 0,05% e 10,4%.** Até a 0.61.0, a nota de janeiro e fevereiro sairia com
  as de 2026 (0,1% e 0,9%). O Comunicado Conjunto da Receita Federal e do Comitê Gestor do IBS, de 23/12/2026, manda destacar as reais desde
  01/01/2027. Vale para a NF-e e a NFC-e do regime normal e do Simples que optou pelo regime regular, e para a prévia do IBS/CBS.
* **O que não muda até 28/02/2027:** o destaque é teste, fica fora do total e não se recolhe; o PIS e a COFINS seguem na nota; o Simples sem a opção não
  destaca. A SEFAZ aceita as duas alíquotas nesse período: a nota emitida pela versão anterior não é rejeitada por isso.
* **`[[aliquotas]]` de 2027 na configuração vale já em janeiro.** Se ela não traz a CBS, entra a publicada que o programa conhece, com aviso.
* **Devolução, em janeiro ou depois, de nota que saiu com a CBS de 0,9%:** informe em `ibscbs.aliquotas` as alíquotas da nota de origem. Sem elas,
  vale a da data da devolução.
* **Prévia do IBS/CBS da NFS-e em janeiro e fevereiro de 2027:** o PIS e a COFINS saem da base, como em 2026. Eles ficavam na base, e a prévia
  mostrava imposto a mais. A nota não muda: quem calcula é a Sefin.
  Na linha de comando, na API e no MCP, a base pedida só com o ano 2027, sem `tributos.data`, volta com um aviso, e o
  `base.ano` diferente do ano da data é recusado.

## 0.61.0 - 2026-12-28

Uma varredura atrás de defeitos, com o programa publicado contra servidores de teste no lugar da SEFAZ e da Sefin: queda no meio do envio, pedidos ao mesmo tempo, troca
de empresa e de ambiente, pasta que não grava. Tudo o que ela achou está corrigido aqui, com um teste para cada caso.

**Podiam sair duas notas da mesma venda**

* **A SEFAZ autorizou e a pasta não gravou.** Com o arquivo preso por outro programa (antivírus, backup) ou o disco cheio, a emissão
  devolvia um erro de pasta e não dizia que a nota tinha saído. Agora a resposta traz a chave e o protocolo, diz que a nota segue pendente e manda
  retomar em vez de emitir outra. Vale também para a inutilização e o EPEC. No Windows, a gravação tenta de novo por até 1 segundo quando outro programa
  segura o arquivo.
* **Chave de idempotência: o programa derrubado no meio da emissão.** Entre guardar a nota e anotar a chave havia um instante em que a repetição
  fazia a segunda nota.
* **Chave de idempotência: preparar e emitir com a mesma chave.** Um pedido à espera de confirmação e uma emissão direta com a mesma chave
  viravam duas notas. Agora a segunda chamada responde 409 e diz qual é o pedido ou a nota.

**Saía outra nota, e não a conferida**

* **O pedido conferido para uma empresa saía por outra.** Trocar o emitente, a série, o regime ou o cadastro da empresa com um pedido do assistente à espera mudava a nota
  depois de conferida; na inutilização, os números saíam de outra série. Agora a confirmação refaz a prévia, compara e recusa. A prévia passa a
  mostrar a série e, na inutilização e nos eventos, quem é o emitente.
* **NFS-e do assistente com série própria.** Com uma série em `[emitente]`, a confirmação pegava o próximo número da série 1 e emitia na série
  configurada. Agora o número é o da série em que a nota sai.
* **Zeros à direita mudavam o valor.** Quantidade e preço com 18 ou mais casas (`1.000000000000000000`) faziam um produto de R$ 1.000,00 sair por
  R$ 170,14, sem erro.
* **NFS-e que já existia com o número da DPS.** A resposta vinha como sucesso, com a nota de outra venda. Agora a API responde 409, o MCP marca erro e
  a linha de comando sai com código diferente de zero, dizendo que a nota do pedido não foi emitida.
* **Certificado de outra empresa.** A NFC-e off-line saía assinada com ele, e a SEFAZ só recusaria depois de o cupom estar com o cliente. Agora o
  programa recusa antes. E o Retomar não reenvia a nota pendente com o certificado de outra empresa: só a consulta.

**Limites do assistente**

* **O limite do dia se passava com a data de ontem.** A NF-e enviada hoje com a emissão de ontem não contava. Agora conta. A NFS-e sem resposta também
  conta, a emissão em andamento não conta mais duas vezes, e repetir a mesma nota não gasta o limite de novo.

**Outros**

* **A venda testada em homologação sai em produção com a mesma chave de idempotência.** Antes a nota de teste segurava a chave.
* **Android: a nota mensal emitida em teste, ou cancelada depois, volta a aparecer como pendente do mês.** Ela ficava marcada como feita.
* **Retomar logo depois de emitir, ou com o relógio atrasado, respondia uma lista vazia.**
* **Cadastro de produtos por CSV: `1.500` é recusado com explicação.** Ele entrava por R$ 1,50.
* **Certificado: o arquivo com dois certificados abre o que vence por último.** Podia abrir o vencido.
* **Biblioteca: a resposta da SEFAZ ou da Sefin que fala de outra chave, do outro ambiente ou de outro conteúdo (`digVal`) não vale mais para a nota
  consultada.** Quando a SEFAZ tem a chave autorizada com outro conteúdo, a nota fica na lista como autorizada, o programa avisa e
  não entrega o XML da pasta como o dela (`outro_conteudo` na resposta). E o XML com milhares de grupos aninhados é recusado em vez de derrubar o programa.
* **NF-e: o desconto maior que o valor do item é recusado antes de enviar,** ainda que outro item o compense no total. A SEFAZ o rejeitava (483).
* **API HTTP: o endereço que não se decodifica responde no envelope `erro`,** como as demais recusas.

Conferido com testes automáticos, com servidores de teste e com notas reais nos ambientes de teste do governo (NF-e em homologação e NFS-e na produção
restrita): emitidas, consultadas e canceladas.

## 0.60.0 - 2026-12-28

* **O pedido conferido no ambiente de testes não sai mais em produção.** Quem trocava a configuração com um pedido do assistente à espera confirmava uma
  nota de teste, e ela saía valendo. Agora a confirmação compara o ambiente com o da prévia e recusa, no programa para Windows, na API e na linha de
  comando. A prévia da NF-e e da NFC-e também passa a dizer o ambiente do `tp_amb` do pedido, e não só o da configuração.
* **Vários emissores no mesmo servidor.** `rustnf serve --emissores PASTA` atende uma empresa por subpasta, cada uma com o seu certificado, a sua
  numeração, as suas notas e os seus tokens, em `/emissores/{apelido}/...`. O token de um não abre o outro, e o emissor com defeito fica fora do ar sem
  derrubar os demais. `GET /emissores`, com o token de administração, mostra a situação de cada um. Veja "Vários emissores no mesmo servidor" no README.
* **O servidor avisa, ao subir, do certificado vencido ou de outro documento.** Antes ele subia calado, e o erro só aparecia na primeira nota recusada.

Conferido com testes automáticos: nenhuma nota foi enviada à SEFAZ nem à Sefin com esta versão.

## 0.59.1 - 2026-12-28

A 0.59.0 não saiu como release: os testes na tela, antes de publicar, acharam os defeitos abaixo. Quem vem da 0.58.0 recebe as duas de uma vez.

* **AC, BA e SP: o programa não manda mais inutilizar número.** A inutilização acabou nesses estados em novembro de 2026 (Ajustes SINIEF 38/2026 e
  40/2026), mas o Retomar mandava inutilizar a nota trocada por um EPEC, o pedido era recusado, e a nota ficava sem resposta para sempre. Agora o
  programa confirma com a SEFAZ duas vezes, com 1 hora entre elas, que ela não tem a nota; aí a tira da lista, guarda o XML em `nfe/puladas/` e segue a
  numeração. Em "Inutilizar números", a tela explica isso no lugar do formulário. Na API e no MCP, o `status` dela é `numero_pulado`.
* **Programa para Windows: "Ver na lista de notas" abre a lista.** Aparecia o detalhe de outra nota, aberto antes.
* **Programa para Windows: o Retomar fala certo da nota trocada por um EPEC.** A lista e a confirmação prometiam reenviar essa nota, e ela só é
  consultada. A tela da nota autorizada também mostra o que falta fazer com a outra, e só diz que a consulta achou a nota quando foi isso mesmo.

Conferido com testes automáticos: nenhuma nota foi enviada à SEFAZ com esta versão.

## 0.59.0 - 2026-12-28

* **API HTTP e MCP: as notas emitidas.** Dá para listar as notas que a empresa emitiu, saber quanto ela faturou no mês, baixar o pacote do contador,
  ver os números pulados e a validade do certificado: `GET /notas`, `/notas/totais`, `/notas/pacote`, `/notas/numeros` e `/certificado`, e as ferramentas
  `listar_notas`, `totais_do_mes`, `pacote_do_mes`, `numeros_das_notas` e `mostrar_certificado`. Um agente responde "quanto faturei este mês" sem abrir o
  programa. Nada disso usa a rede, e o documento do cliente sai mascarado na lista.
* **MCP: cada ferramenta diz se só lê ou se tem efeito fiscal** (`annotations`), para o cliente saber quando pedir confirmação à pessoa. As marcas seguem
  o perfil do token.
* **API HTTP: o contrato em OpenAPI 3.1.** `GET /openapi.json` (sem token) e o comando `rustnf openapi` entregam a descrição de todas as rotas, com os
  campos de cada pedido, para gerar o cliente na linguagem que você usa ou abrir numa ferramenta de testes.
* **Pedido em JSON com o preço da etiqueta** (API, MCP, linha de comando e biblioteca). `itens[].preco_etiqueta` é o preço que o cliente viu: o programa
  acha o valor sem o IBS e a CBS, e a nota fecha nesse preço. `troco: "auto"` calcula o troco do que foi pago em dinheiro.
* **Simples Nacional no regime regular do IBS e da CBS** (programa para Windows, linha de comando, API e MCP). Quem optou (LC 214/2025, art. 41, § 3º)
  informa em Configurações a data em que a opção começa a valer: a partir dela a NF-e e a NFC-e levam os dois impostos e o `tpRegimeIBSCBS`.
* **Programa para Windows: a venda da nota sem resposta sai em contingência no lugar dela.** Com a SEFAZ fora do ar, a tela da nota parada oferece o EPEC
  com número novo. As duas notas ficam ligadas, e o Retomar diz se a primeira precisa ser cancelada ou se o número deve ser inutilizado.
* **Programa para Windows: o Retomar que não abriu o certificado não solta mais a nota pendente.** O formulário voltava aberto, e enviar de novo criava
  outra nota da mesma venda.
* **Programa para Windows: o EPEC com o serviço parado (108 e 109) fica como nota sem resposta.** A tela dizia que a nota não tinha saído, mas ela ficava
  pendente na pasta, e enviar de novo criava outra nota da mesma venda. Agora o caminho é o Retomar.
* **Android: a digital ou o PIN do celular para emitir e cancelar.** Ligue em Certificado: a senha guardada só abre depois que você se
  identifica.
* **Linux: o programa abre no Debian 12 em diante e no Ubuntu 22.04 em diante.** A 0.58.0 exigia a glibc 2.43 e só abria em distribuição muito nova.
* **Linux e containers: o servidor para limpo no `docker stop` e no systemd.** O SIGTERM o derrubava sem esperar a emissão em curso.

## 0.58.0 - 2026-12-27

* **Carta de correção: a resposta que se perde não prende mais as seguintes.** Se a SEFAZ registrava a carta e a resposta não chegava, a próxima, com
  outro texto, repetia o número da primeira e era recusada (rejeição 573) em toda tentativa. Agora o programa busca a carta anterior, guarda na pasta e
  mostra o texto dela, para a pessoa juntar as correções e enviar de novo. Se a consulta da SEFAZ não mostra a anterior, a nova sai com o número
  seguinte, e um aviso diz isso. O comprovante e o insucesso de entrega também são achados e guardados. O cancelamento
  deles não se confunde mais com o de outro comprovante. O formulário conta as cartas que a SEFAZ mostrou ter, mesmo as que não estão na pasta, e
  o detalhe da nota avisa quando falta alguma.
* **"Conferir na SEFAZ" e `rustnf nfe consultar`:** a carta, o cancelamento e os eventos de entrega que a SEFAZ tem e a pasta não tinha são guardados
  ao lado da nota (`eventos_guardados` no JSON).
* **Biblioteca:** `eventos_legiveis` lê os eventos da consulta sem parar no que está fora do leiaute; `ProcEvento::correcao` e `protocolo_cancelado`
  devolvem o texto da carta e o protocolo do evento cancelado.
* **NF-e do Simples Nacional: some um aviso que assustava à toa.** O programa dizia que a SEFAZ podia recusar a nota por causa do IBS e da CBS
  (rejeição 1022). A Nota Técnica 2025.002 v1.60, em produção desde 14/12/2026, dispensa o Simples sem regime regular dessa regra. O XML da nota
  não muda.
* **Biblioteca:** `TipoAviso::SimplesSemGIbscbs` (código `simples_sem_gibscbs`) deixa de existir.
* **Biblioteca:** `reforma::valor_final` calcula o valor final do produto, do desconto e das despesas (Nota Técnica 2026.012, preço de gôndola), a
  partir do preço da etiqueta ou dos valores brutos. Os campos ainda não vão ao XML: o esquema oficial não saiu.
* **Pedido em JSON:** `itens[].seletivo.ajuste_tolerancia` soma ou tira um centavo do Imposto Seletivo, para o preço da etiqueta fechar.
* **App para Android:** bibliotecas da tela atualizadas, com as mesmas cores e os mesmos passos de antes.

## 0.57.0 - 2026-12-27

* **Nova NF-e: a classificação do IBS/CBS de um produto não passa mais para outro NCM.** Se ela mudava em Produtos com a nota aberta e o NCM (ou o
  código) era trocado na nota, a antiga ficava no item sem aviso, e podia ser guardada em Produtos com o NCM novo. O mesmo valia para a nota anterior
  usada como modelo. Agora ela sai do item, e a conferência diz. A que a pessoa digita para o NCM novo fica.
* **Caixa, a partir de 01/03/2027: a NFC-e off-line recusada por ter saído sem o IBS e a CBS.** O programa diz, ao abrir a correção, que ela vai ser
  recusada, porque pôr o imposto muda o valor da nota. Antes, a pessoa só sabia depois de tentar emitir.

* **Notas da pasta, a partir de 01/03/2027: o valor é o que o cliente paga.** A lista, o detalhe, a planilha (CSV), os totais, os limites do agente e
  as notas recebidas mostravam o valor sem o IBS, a CBS e o Imposto Seletivo, que somam por fora do preço. Agora mostram o total do DANFE, e o
  detalhe diz quanto é imposto. Em 2026 os dois valores são iguais.
* **Correção de NFC-e off-line, a partir de 01/03/2027:** pela API ou pela linha de comando, trocar a classificação do IBS/CBS mudaria o que o
  consumidor pagou, e a correção passava. Agora ela é recusada, com os dois valores na mensagem.
* **Pedido em JSON de empresa do regime normal (CRT 3) sem o IBS e a CBS:** a conferência avisa antes do envio (`sem_ibscbs`). Em homologação a SEFAZ
  recusa essa nota desde 01/07/2026 (rejeição 1115); em produção ela passa, mas o preenchimento é obrigatório pela legislação.
* **Biblioteca:** `Total::da_nota` dá o total da nota, e `TipoAviso::SemIbsCbs` é o aviso novo. O `valor` da nota na API e no índice da pasta passa a
  ser esse total.

## 0.56.1 - 2026-12-26

* **NFS-e: um erro 404 da rede não vale mais como "a nota não existe".** Um proxy ou antivírus que responde no lugar da Sefin fazia a consulta dizer
  que a nota não existia. No pior caso, a Sefin avisava que o número já tinha nota e o programa mandava conferir a numeração, em vez de recuperar a
  nota. Agora só a resposta da própria Sefin prova que a nota não existe; nos outros casos, a nota fica pendente e o programa manda reenviar a mesma.
  Vale também para a nota que ficou sem resposta: ela só sai da pasta como "não emitida" quando a Sefin diz isso.
* **"Testar conexão" da NFS-e:** a resposta de um proxy não conta mais como certificado aceito.
* **Biblioteca:** `consultar_dps`, `consultar_nfse`, `consultar_evento` e `cancelada` devolvem `Erro`, e não `NaoEncontrada`, no 404 que não é da Sefin
  e na consulta da DPS respondida com 200 sem a chave.
* **Textos:** as mensagens e o registro dos pedidos chamam o programa para Windows pelo nome.

## 0.56.0 - 2026-12-25

* **Empresa do regime normal (CRT 3): a nota do programa para Windows leva o IBS e a CBS.** Vale para a Nova NF-e e para o Caixa. Sem o grupo, a
  nota é recusada em homologação desde 01/07/2026 (rejeição 1115). O programa calcula a base sozinho: tira o ICMS, o fundo de pobreza, o DIFAL e,
  até 28/02/2027, o PIS e a COFINS.
* **A partir de 01/03/2027, no Caixa, o preço do produto é o da etiqueta, já com a CBS e o IBS.** O cliente paga exatamente ele, a nota leva o
  valor sem o imposto e o cupom impresso mostra o preço da etiqueta. Na Nova NF-e, os dois somam por fora do preço.
* **Produtos:** a tela ganhou a classificação do IBS/CBS, com o "Buscar classificação". Vazia, vale a tributação integral (000001).
* **Caixa no regime normal sem o regime do PIS e da COFINS nas Configurações:** o cupom sairia com os dois zerados. Agora o programa pede o regime
  antes de emitir.
* **Empresa sem inscrição estadual:** até 28/02/2027 a base do IBS e da CBS passa a tirar também o PIS e a COFINS.
* **O que muda em Produtos vale na hora.** O Caixa e a Nova NF-e liam o cadastro só ao abrir o programa: um preço novo só chegava à venda depois de
  fechar e abrir de novo. Agora as duas telas o leem ao serem abertas.
* **Caixa:** o produto cadastrado na hora da venda não toma mais o código de outro que a linha de comando, a API ou o MCP gravou com o Caixa aberto.
* **Nova NF-e:** o produto digitado com o código e o NCM de um do cadastro leva a classificação do IBS/CBS dele. Se a nota leva outra, a conferência
  avisa, e a que o cadastro já tem só muda na tela Produtos.
* **Classificação mudada por outro programa:** o Caixa e a Nova NF-e releem o cadastro na hora do envio. O cupom segue a classificação nova, com o
  mesmo total; na Nova NF-e, a nota não sai e a tela pede para conferir de novo.
* **Caixa aberto de um dia para o outro:** o cupom sai com as alíquotas do IBS e da CBS do dia da venda, e não do dia em que a tela foi aberta.
* **Cadastro de produtos que não se lê:** a nota com produto sem classificação espera, em vez de sair com a tributação integral sem avisar.
* **Pedido em JSON:** `itens[].ibscbs.ajuste_tolerancia` soma o centavo que fecha o preço da etiqueta, dentro da tolerância da SEFAZ.
* **Biblioteca:** `reforma::preco_final` acha o valor sem o IBS e a CBS a partir do preço com eles.

## 0.55.0 - 2026-12-25

* **NF-e com produto da lista do Imposto Seletivo: a falta do imposto é recusada antes do envio.** A partir de 15/03/2027 (homologação 25/01/2027), a
  SEFAZ recusa a NF-e em que o NCM está na lista e o item vai sem o grupo do imposto (rejeição 1013). O programa passa a recusar na mesma
  data, sem gastar o número; antes dela sai só o aviso, com o dia. Vale também para quem revende o produto já tributado, que informa o
  `cst` 410 com o `cclass_trib_is` 410003.
* **Imposto Seletivo no programa para Windows.** Na Nova NF-e, o produto da lista pergunta se a empresa compra pronto e revende ou se
  fabrica, pede só o que falta (teor alcoólico, por exemplo) e mostra a conta. A partir de 01/03/2027 o imposto soma no total, no
  pagamento e nas parcelas. A tela Produtos já guarda a resposta. A venda que destaca ICMS e paga o Imposto Seletivo ao mesmo tempo ainda
  não sai pelo programa para Windows: use o pedido em JSON. O Caixa vende o produto já tributado; o que paga o imposto sai pela Nova NF-e.
* **Cadastro de produtos:** ganhou o grupo `seletivo`, também na planilha CSV, na API HTTP e no MCP. Ele completa o `seletivo` que o item do pedido traz sem a classificação.
* **Empresa sem inscrição estadual, na Nova NF-e:** a partir de 01/03/2027 o total, o pagamento e as parcelas somam também a CBS e o IBS da
  nota, que são cobrados por fora. Antes, a tela mandaria o pagamento só com o valor dos produtos.
* **Tela Produtos:** trocar o código de um produto não perde mais o GTIN e os outros dados que a tela não mostra, e o código que já é de
  outro produto é recusado, em vez de ficar no lugar dele.
* **NFC-e:** o aviso do produto sem o Imposto Seletivo não sai mais. A regra é só da NF-e.
* **Produtor rural:** é dispensado. Com CPF e inscrição estadual, o programa já sabe; com CNPJ, informe `emit.produtor_rural` no pedido.
* **Biblioteca:** `nfe::montagem::Emitente` ganhou o campo `produtor_rural`; quem monta a estrutura à mão o preenche. A quantidade
  tributável zerada segue recusada, sem o código 1018, que a NT riscou.

## 0.54.1 - 2026-12-25

* **DANFE da NF-e: o frete aparece mesmo sem transportadora.** No leiaute da Reforma Tributária (notas emitidas desde 01/12/2026), a nota com frete
  de 0 a 4 e sem transportadora, placa e volumes saía sem o quadro "Transportador / Volumes Transportados", e a folha não dizia por conta de
  quem é o frete (NT 2026.010, item 4.6). Com "sem transporte" (9) e mais nada informado, o quadro continua fora. O XML não muda: basta
  gerar o PDF de novo. Numa nota com muitos itens, o quadro pode levar um item para a folha seguinte.

## 0.54.0 - 2026-12-25

* **Emissões ao mesmo tempo não falham mais pelo número.** Duas janelas ou vários processos emitindo na mesma pasta podiam escolher o
  mesmo número, e a segunda NF-e, NFC-e ou EPEC era recusada. Agora ela leva o número seguinte. O número dito no pedido nunca muda.
* **NFC-e: a frase da recusa mostra o texto da SEFAZ como ele veio.** O programa trocava "NF-e" por "NFC-e" também dentro do motivo da
  SEFAZ. A nota sem resposta também passa a dizer "NFC-e" no erro.
* O motivo da SEFAZ sai sempre com ponto final antes do que o programa acrescenta.
* **Endereços da NFS-e na configuração:** `[sefin.urls]` (`sefin` e `adn`) e `[sefin].ca_pem`, como a NF-e já tinha em `[nfe.urls]` e
  `[nfe].ca_pem`. É para quem desenvolve um sistema e tem um servidor de teste seu, que responde no lugar da Sefin. O rustnf não traz
  esse servidor, e quem só emite notas não precisa mexer nisso.
* **NFS-e: a nota que já existia e está cancelada não passa mais por emitida.** Com uma pasta de notas nova, o número da DPS podia ser o de
  uma nota antiga e o programa dizia "autorizada" mesmo com ela cancelada ou substituída. Agora ele confere, avisa que a nota do pedido
  não foi emitida e guarda a antiga com a situação certa.
  A resposta da emissão traz `cancelada` na nota recuperada, como a consulta já trazia.
* **NFS-e cancelada pelo fisco é reconhecida.** A consulta, a emissão e o `notas atualizar` procuravam só o cancelamento do emitente e a
  substituição (o `atualizar`, também o deferido). Agora procuram o deferido em análise fiscal (105104) e o por ofício (305101). Se a Sefin
  não responde sobre um deles, a resposta é "não deu para saber" (`null`), e não mais "não cancelada".
* **Chave de idempotência na NFS-e:** quando o número dado pela pasta era o de uma nota antiga já cancelada, repetir com a mesma chave sai
  com o número seguinte. A nota da própria chamada anterior, cancelada depois, não é refeita sozinha: a resposta pede outra chave.
* **App Android:** a nota que já existia na Sefin e não é a do pedido (cancelada, substituída ou com outros dados) aparece como não emitida.
  Antes a tela dizia "Nota autorizada" e dava a nota do mês por feita.
* No Windows, o programa compilado sem otimização (`cargo run`) não cai mais ao emitir NFS-e.
* **Em produção, a nota só vai a endereço do governo.** Com `[sefin.urls]` ou `[nfe.urls]` apontando para fora de `.gov.br`, o rustnf
  recusa a operação em produção e nada é enviado: NF-e, NFC-e e NFS-e, no programa para Windows, na linha de comando, na API e no MCP. Antes a NF-e
  aceitava, e o DANFE saía sem o "SEM VALOR FISCAL", que só o ambiente de teste imprime. No ambiente de teste o endereço próprio
  continua valendo, e o programa para Windows mostra o selo "Endereço não oficial: as notas não valem".
* Na tela de NF-e nova, o selo do alto da tela mostrava o ambiente da NFS-e. Agora mostra o da NF-e.

## 0.53.0 - 2026-12-24

* **NT 2025.002 v1.62 (24/12/2026):** a SEFAZ confirmou a cobrança do IBS e da CBS em 01/03/2027. Até 28/02/2027 a nota passa com as
  alíquotas do IBS de 2026 ou de 2027 (antes a de 2027 era recusada aqui em produção, 1026 e 1036) e, na emitida desde 01/01/2027, com a
  CBS de 0,9% ou de 10,4% (1037). A nota emitida em 2026 segue com a CBS de 0,9%. A recusa diz as duas alíquotas que valem.
* A devolução, a nota complementar e as de crédito e de débito que a NT lista deixam de ter a alíquota da CBS conferida desde 01/01/2027,
  e não só a partir de março.
* Compra governamental de União, estado, DF ou município: a alíquota do IBS não é mais conferida pela 1026 e pela 1036 em 2026.
* Monofasia de combustíveis: a forma da CBS é conferida também pela data da emissão (1245, 1246, 1258 e 1259). A homologação já pede o
  valor por unidade em 01/01/2027; a produção, em 01/03/2027, e até lá aceita as duas formas. Na devolução, no complemento e no
  retorno, a nota de origem de janeiro ou fevereiro de 2027 conta como de 2027: só a emitida antes disso libera o percentual.
* **Tabela cClassTrib da IT 2025.002 v1.80:** 182 códigos, 9 novos (200057 a 200059, 410038, 410039, 510002, 550030, 550031 e 820010). O
  200015 não vale mais na NFC-e; o 550024 e o 550025 passam a valer na NF-e.
* NT 2026.011 v1.01 lida: os eventos já seguiam a lista nova dos canceláveis.
* Na biblioteca: `nfe::vigencias` ganha `nt2025_002.v1_62` e `nt2025_002.cbs_ad_rem`.
* **CFOP 1.949 e 2.949 aceitos em toda nota de retorno.** A montagem recusava (327) a nota de crédito 03 e 06 com esses
  CFOP, que a NT 2026.009 liberou em todas as situações da regra I08-140.
* **Nota de débito 09 (retorno por recusa parcial):** o CFOP de devolução só é cobrado (327 e 1179) a partir de
  22/02/2027 em homologação e de 22/03/2027 em produção, como no cronograma da NT 2025.002 v1.60. Antes a montagem o
  exigia desde a vigência do PL_010i.
* **EPEC no lugar de uma NF-e sem resposta: o programa que fecha no meio não emite mais a venda duas vezes.** As duas
  notas só eram ligadas depois da resposta da SEFAZ. Se o programa fechasse antes, a retomada autorizava as duas. Agora
  a ligação é gravada antes do envio, e se desfaz se o EPEC for recusado.
* **NF-e de EPEC que a SEFAZ diz não ter:** a retomada registra o EPEC de novo, o da mesma nota, antes de transmiti-la.
  Antes a nota era recusada (468) e saía da pasta, e o EPEC podia existir no Ambiente Nacional. Recusado de novo, a nota
  só sai da pasta quando a recusa prova que não há EPEC dela. Se o EPEC não chegou em 1 dia, que é o prazo do
  registro, a retomada confirma com outra consulta, 1 hora depois, e a nota sai da pasta com o `status` `epec_vencido`.
  O número dela se inutiliza.
* **Retomar e trocar por EPEC não correm ao mesmo tempo.** Com duas janelas abertas, a retomada podia reenviar a nota que o
  EPEC estava substituindo. A segunda operação recebe um conflito e nada vai à SEFAZ.
* **Duas janelas na mesma nota.** Enquanto uma emissão espera a resposta, outra janela pode retomar a mesma nota ou trocá-la
  por um EPEC. A recusa da primeira (656, por exemplo) não tira mais a nota da pasta nem libera o número. Se a primeira for
  autorizada depois da troca, ela sai com o aviso `venda_ja_em_epec`, que manda cancelá-la.
* Recusada com 656 (consumo indevido) ou 999 na retomada, a nota segue pendente. Antes ela saía da pasta e o número voltava a
  ficar livre.
* A nota autorizada cuja venda também saiu em outra NF-e, por EPEC, pede o cancelamento na lista do programa para Windows e no
  `rustnf nfe notas listar` (no JSON, `a_fazer`).
* Com o EPEC ainda sem resposta, a nota autorizada que ele trocou não pede mais o cancelamento: pede para retomar antes.
* Cancelada ou denegada a NF-e do EPEC, o programa avisa que a nota que ela substituía pode valer, também na consulta.
* **A venda com duas notas autorizadas não passa mais em silêncio.** Quando a original sai autorizada antes e o EPEC se resolve numa
  retomada de depois, a linha do EPEC manda cancelar a original. A consulta de qualquer uma das duas diz o que fazer: cancelar
  esta, cancelar a outra ou esperar a resposta do EPEC. No programa para Windows, a retomada deixa de dizer que tudo foi resolvido.
* A retomada anota a tentativa na pasta antes de ir à SEFAZ. Se a pasta não grava, ela só consulta.
* A nota em EPEC que a SEFAZ da UF recusa com 468, porque ainda não recebeu o EPEC do Ambiente Nacional, pede só espera.
* A recusa na retomada sai como recusa (código de saída 3), e não como falha de rede. Se a nota segue na pasta, a mensagem
  avisa que ela ainda pode valer e que não se emite outra.
* EPEC recusado porque o número já está usado (485, 661, 662): o número não volta a ser o próximo livre.
* EPEC que nem monta (data de mais de 1 dia, série, destinatário) não deixa nota pendente na pasta.
* No programa para Windows, a nota do outro ambiente, o EPEC vencido e o EPEC recusado dizem o que aconteceu. Antes apareciam como "sem
  resposta" ou "recusada".
* **A retomada só leva à SEFAZ as notas do ambiente configurado.** A SEFAZ de produção responde que não tem a nota de
  teste, e essa resposta liberava a inutilização do número. A nota do outro ambiente volta com `status`
  `outro_ambiente`.
* A inutilização recusa a pasta da NFC-e: o pedido é do modelo 55 e gastaria o número de uma NF-e.
* Quem usa a camada `rustnf-app` como biblioteca: `NotasNfe::vincular_substituicao` saiu. O EPEC com `substitui` preenchido
  toma o lugar da pendente no próprio `guardar_pendente`.
* Na camada `rustnf-app`: `DuasNotas` diz o que fazer com a venda que tem duas notas. `Consultada::aviso` passa a ser
  `Option<DuasNotas>`, e `Registrado` e `Retomada` ganham o campo `duas_notas`. O JSON não muda: o texto segue em `aviso`.
* Na biblioteca: `TipoAviso::VendaJaEmEpec`, que só a emissão produz.
* Na biblioteca: `ClienteSefaz::conferir_epec` diz se o EPEC monta, sem ir à rede.
* Na biblioteca: `ResultadoEvento::ja_registrado` (a SEFAZ respondeu 573). Quem constrói a estrutura à mão precisa do campo.
* Na biblioteca: `limbo::varrer` não reenvia a NF-e de EPEC (`tpEmis` 4) que não consta, e `limbo::e_de_epec` diz qual é.
* **NT 2026.007 v1.12** (homologação 11/01/2027, produção 18/01/2027): a devolução pode levar o `ICMSUFDest` fora da
  operação do DIFAL, e a 161 deixa de valer para o ICMS da importação do emitente sem IE (a importação ainda não é montada: ver 525).
* **A NF-e interestadual do MEI a consumidor final deixa de ser recusada aqui com 694.** A dispensa do DIFAL valia só para o CRT 1; vale
  também para o CRT 4, para as finalidades 5 e 6 e para o recebimento do pagamento da compra governamental.
* O CFOP com barra, hífen, ponto ou parênteses é lido igual em todas as regras. Antes `5.921` perdia a exceção da rejeição 321.
* O CFOP de importação que exige a DI é recusado antes do envio (525): a montagem não escreve a DI nem o Imposto de Importação.
* A rejeição 1038 (sem `DFeReferenciado`) só é cobrada do débito 09, do bem móvel usado e do item com `gEstornoCred` a partir da
  3ª onda da NT 2025.002 v1.60 (homologação 29/03/2027, produção 26/04/2027).
* CSOSN e CFOP conferidos antes do envio: 600 (não contribuinte), 782 e 337 (MEI), 590 e 591 (código do outro regime) e 159
  (CFOP que o contribuinte exclusivo do IBS/CBS não pode usar).
* Programa para Windows: a empresa sem inscrição estadual vê, no próprio produto, que a SEFAZ não aceita o CFOP da venda comum e quais operações saem.
* **NFS-e: o regime do prestador é conferido antes do envio.** Dedução, benefício municipal, retenção do ISS, alíquota e tributos
  federais de quem é MEI, ME/EPP ou tem regime especial seguem as regras do Anexo I da Sefin (E0172, E0438 a E0455, E0533 a E0537,
  E0583, E0588, E0594, E0596, E0612 a E0640, E0675 e E0676). Antes a recusa vinha da Sefin.
* O pedido aceita `beneficio_tipo` (1 isenção, 2 redução em percentual, 3 redução em valor, 4 alíquota diferenciada) e
  `convenio_ativo` (o município de incidência está ativo no Sistema Nacional). Nenhum dos dois vai no XML. Sem `convenio_ativo`, só é
  recusado o que as duas situações do município recusam.
* A alíquota padrão da configuração não entra mais na nota com benefício de isenção ou de alíquota diferenciada, nem onde o
  `convenio_ativo` do pedido a proíbe.
* **A NF-e em EPEC que a SEFAZ da UF recusa se corrige com a mesma chave.** Antes ela ficava em EPEC para sempre: a recusa se
  repetia a cada retomada, e não havia como mandar outra versão. Agora o pedido corrigido, com o mesmo número e a mesma série,
  gera a nota com a mesma chave e a transmite, na linha de comando, na API, no MCP e no programa para Windows ("Corrigir e transmitir"). O que o
  EPEC registrou (destinatário, valor, ICMS) não pode mudar: a diferença é recusada antes do envio.
* A NF-e que o EPEC substituiu só pede cancelamento depois que a do EPEC sair autorizada. Se a do EPEC já foi recusada uma vez, a
  outra pode ser a única que vale.
* O programa para Windows só abre a correção que, sem ninguém editar, daria a mesma nota: o que o assistente não preenche (código de barras, dados
  adicionais, local de entrega) não se troca calado. As outras se corrigem pela linha de comando ou pela API, e a tela diz por quê.
* Programa para Windows: a conferência do cancelamento só diz que ele não está registrado quando a SEFAZ responde isso. Antes dizia também quando ela
  não respondia.
* **O cupom da NFC-e off-line não se perde.** Quando a nota sai corrigida, ou a SEFAZ a recusa porque o número já é de outra (539),
  o XML que o consumidor levou fica em `recusadas/`, na pasta da NFC-e.
* A consulta de uma nota que outra janela está enviando ou corrigindo não mexe na pasta, e diz isso (`aviso`). Antes o protocolo
  podia ir para o XML errado.
* A nota recusada de novo pela retomada volta a editar no programa para Windows, com o motivo e a mesma chave.
* Na camada `rustnf-app`: `Emitida` ganha `duas_notas`, `Consultada` ganha `em_outra_janela`, e `DuasNotas` ganha
  `CorrijaEstaAntes` e `RetomeEstaAntes`.
* Exemplo do programa para Windows: `--nfe-emissao epec-recusada`.
* **Nota de serviço enviada sem resposta da Sefin fica anotada na pasta.** Antes só a mensagem na tela dizia que ela podia existir.
  A lista de notas avisa, e a conferência (`rustnf notas atualizar`, API, MCP e programa para Windows) pergunta à Sefin por ela: a que foi
  emitida entra na pasta. A anotação é gravada antes do envio, então vale também para o programa que fechou esperando a resposta.
  Sem poder gravar na pasta de notas, a emissão para antes de sair.
* `rustnf notas atualizar` sai com o código 4 também quando uma nota enviada segue sem resposta.
* A linha de comando avisa quando a nota recuperada não é a do pedido (outra venda já usou o mesmo número). Antes só o JSON dizia.
* **Nota de teste não entra mais na soma das que valem**, no programa para Windows, nem na exportação para o contador (`notas exportar --para` e
  `nfe notas exportar`) quando a configuração está em produção.
* Programa para Windows: fechar com as Configurações alteradas pergunta antes; a recusa antes do envio aparece na tela; a busca de serviço sem
  resultado diz isso.
* Android: voltar ou girar a tela no meio do cancelamento não perde o desfecho; a tela da senha não sai em captura; há botão para
  remover o certificado; a confirmação diz se a nota é de teste ou de produção; sem internet, uma mensagem só, e outra quando a
  conexão segura é que falha (relógio errado do aparelho, certificado vencido).
* Em Linux, os arquivos que o programa grava deixam de ser legíveis por todos os usuários da máquina (só o usuário e o grupo dele leem).
* Release: cada action presa pelo commit, sem cache, e `--locked`.
* Programa para Windows: "Abrir o PDF" na tela da nota de serviço autorizada.
* Android: a nota de todo mês guarda se o cliente retém o ISS. A que foi gravada antes desta versão pergunta.
* Android: na nota de todo mês e na tela do certificado, tocar no texto ao lado da caixinha também marca.
* Programa para Windows: nas Configurações, o município se acha pelo nome. Antes só o código do IBGE servia.
* Programa para Windows: no primeiro uso, a situação no Simples Nacional se escolhe. Antes vinha marcado "Não optante".
* Programa para Windows: os textos de sucesso e de aviso ganharam contraste no tema claro.
* Programa para Windows: na conferência do cancelamento da NF-e, a tela diz o que a SEFAZ respondeu (serviço parado, em processamento) em vez de
  "não respondeu".
* Na biblioteca: `nfse::id_da_dps` dá o Id da DPS sem montar o XML.
* Dependências atualizadas (110 pacotes no `Cargo.lock`).

## 0.52.0 - 2026-12-23

* **NFC-e sem internet recusada pela SEFAZ agora tem conserto.** O consumidor já levou o cupom, então a nota se
  corrige com a mesma chave: no Caixa, "Corrigir esta venda" em "Fechar o caixa"; na linha de comando, na API e no
  MCP, o pedido corrigido com o `numero` e a `serie` dela. O valor, item a item, o ICMS, o consumidor e a data não
  mudam (Ajuste SINIEF 19/16, cláusula 11ª, § 1º, III).
* **A nota de homologação não gasta mais o número da produção**, na NF-e e na NFC-e. A pasta se separa sozinha na
  primeira gravação: a produção recebe de volta os últimos números da série que foram de notas de teste, e só eles. Um
  número que a pasta não sabe de quem é continua gasto. Confira com `rustnf nfe notas numero`.
* **NF-e emitida pelo EPEC com a resposta da SEFAZ perdida** agora é transmitida pela retomada; antes ela ficava
  parada. Quando a venda já saiu em outra nota por EPEC, a retomada só consulta a primeira e devolve em `a_fazer`
  o valor `falar_com_o_contador`, porque só uma das duas pode ser transmitida.
* **A inscrição municipal deixa de ser obrigatória no programa para Windows.** A Sefin recusa a nota com ela no
  município que não a registrou no cadastro nacional (E0120).
* **App Android: ME/EPP e não optante do Simples emitem.** "Sua empresa" ganha o regime de apuração, o percentual de
  tributos e a alíquota do ISS; antes toda nota deles era recusada (E0166, E0712 e E0713). **Quem já usava o app como
  ME/EPP ou não optante precisa completar esses campos.**
* **App Android: opção de ISS retido pelo cliente**, e a confirmação diz quem recolhe o ISS.
* **App Android: trocar do teste para a produção não leva mais o número do teste.** Certificado vencido não aparece
  mais como pronto, e quem não guarda a senha a digita na hora de emitir, cancelar ou testar a conexão.
* Na biblioteca de aplicação: em `NotasNfe`, `proximo_numero`, `consumir_numero`, `definir_proximo`, `pulados` e
  `ocupante` passam a receber o ambiente; `Inutilizacao` ganha `ambiente`. O arquivo da faixa inutilizada em
  homologação termina em `-homologacao-procInutNFe.xml` (#137).

## 0.51.0 - 2026-12-23

* **Imposto Seletivo na NF-e e na NFC-e (NT 2026.013).** O item ganha o campo `seletivo`: a biblioteca confere o CSTIS, o
  cClassTribIS e o NCM nas tabelas oficiais (IT 2026.004), calcula o imposto e escreve o grupo `IS` e o `ISTot`. Vale em
  homologação a partir de 25/01/2027 e em produção a partir de 02/02/2027. A cobrança do imposto começa em 01/03/2027,
  com a do IBS e da CBS: antes disso o valor não soma no total da nota. Produto da lista sem o grupo dá aviso, porque a
  rejeição (1013) ainda não tem data. **O esquema XSD do leiaute novo ainda não foi publicado**; o grupo segue a tabela da Nota Técnica
  (#135).
* **A alíquota do IBS e da CBS é conferida pela data da emissão.** O pedido preparado em fevereiro de 2027 e emitido em
  março sairia com a alíquota do período de testes, e a SEFAZ recusaria. Agora a montagem recusa antes (1026, 1036, 1037,
  1313 e 1314) e diz a alíquota certa. Na biblioteca: refaça o `ibscbs` do item guardado com a data da nota
  (#135).
* Rejeições que a conferência passa a dizer antes do envio: 508 (CST com não contribuinte), 794 e 864 (indicador de
  presença), 871 também na nota de ajuste, 866 e 869 em toda finalidade, 904 (tPag 90 com valor) e 353 (CST 51 em RJ, SP e
  PR só com o ICMS da operação). **Pedido que a SEFAZ recusaria por isso agora dá erro aqui** (#135).
* **Previsão da nota:** a recusa que cita o dia conferido não aparece mais como nova em cada data de mudança (#135).
* **DANFC-e e DANFE avisam quando os preços saem sem o IBS, a CBS e o IS.** O Manual do DANFE NFC-e 6.1 (3.1.2 e 3.1.3) e a
  NT 2026.010 (4.8 a 4.13) exigem o preço com os tributos. Quando a nota soma os tributos no total mas não deixa calcular o
  preço de cada item, o documento continua saindo com os valores do XML, e agora isso é dito: na linha de comando, no
  cabeçalho `X-RustNF-Aviso` da API HTTP, no texto do MCP e no programa para Windows (Caixa, detalhe da nota e recebidas) (#134).
* Documentação: o preço com os tributos no cupom estava descrito como facultativo; facultativos são só os tributos por item.
* Na biblioteca: `Danfce` ganha `precos_sem_tributos`; o JSON do DANFE, `rtc.precos_sem_tributos` (#134). `Item` ganha
  `seletivo`; `ItemIbsCbs`, `cbs_zero_ok` e `publicadas`; `TipoAviso`, `SemImpostoSeletivo` e `SeletivoAntesDaCobranca`;
  módulo novo `reforma::seletivo` (#135). Quem monta essas estruturas à mão preenche os campos novos.

## 0.50.0 - 2026-12-22

* **A cobrança do IBS e da CBS começa em 01/03/2027.** É o novo padrão, pelo acordo homologado no STF em 21/12/2026 nas
  ADIs 8.053 e 8.071, com eficácia imediata. Janeiro e fevereiro de 2027 seguem as regras de 2026. Falta o referendo do
  Plenário, sem data marcada, e a SEFAZ ainda não publicou orientação para a emissão desses dois meses. Para voltar à
  data da LC 214/2025: `[reforma] inicio_cobranca = "2027-01-01"` na configuração, `RUSTNF_INICIO_COBRANCA` ou, na
  biblioteca, `definir_inicio_cobranca` (#131).
* **Previsão da nota.** O início da cobrança entra como dia de mudança, e o pedido é relido em cada data, com as
  alíquotas dela; antes só a data da emissão mudava. Na linha de comando, o texto diz quando a conferência de um ambiente
  parou antes do fim (#131).
* **DANFC-e com o preço que inclui o IBS, a CBS e o IS.** Quando o `vNFTot` soma os tributos dos itens e nenhum preço
  anunciado foi informado, o cupom (PDF e ESC/POS) tira do próprio XML o unitário, o total do item, os acréscimos e o
  desconto com os tributos, e a conta impressa fecha no valor a pagar. Se a nota não fecha nessa conta, saem os valores
  do XML, como antes (#132).
* **DANFE e DANFC-e: a sobra do arredondamento tem limite.** Até 5 centavos por item e 50 por nota; acima disso saem os
  valores do XML. Com quantidade grande e unitário de muitas casas, uma diferença de reais podia ir para o frete ou o
  desconto. A nota em que só parte dos itens soma os tributos também sai com os valores comerciais (#132).
* **Crédito presumido da CBS com o emitente no CRT 2 sem o regime regular: recusado.** A CBS dele é a do Simples. O
  crédito do IBS continua aceito (#132).
* **OpenSSL 4.0.4** na conexão com a Sefin e as SEFAZ, no lugar do 3.6, com teste da renegociação TLS contra um servidor de
  verdade (#130).
* Na biblioteca: `Mudanca` ganha `inicio_da_cobranca`; `Danfce`, `valores_comerciais`; nova
  `montagem::previsao_do_pedido`; `INICIO_COBRANCA_PADRAO` passa a 01/03/2027 (#131, #132).

## 0.49.0 - 2026-12-22

* **NF-e de entrada do bem móvel usado, com o crédito presumido.** A compra do usado de pessoa física para revenda
  (cClassTrib 410017, art. 171 da LC 214/2025) aceita o `cred_pres`: o CST 410 não leva o `gIBSCBS`, e o crédito era
  recusado por isso. Na monofasia (CST 620) e nos outros grupos o crédito pedido sumia do XML sem aviso; agora sai ou é
  recusado (#128).
* **Crédito presumido: a declaração de pagamento ao fornecedor.** `cred_pres.declaracao_pagamento` põe o `xDecPag` com o
  texto do leiaute; a biblioteca nunca a supõe. O código 04 passa a exigi-la em 26/04/2027 (homologação 29/03/2027,
  rejeição 1325); até lá a montagem avisa (`credito_sem_declaracao`). `cred_pres.sem_acento` escolhe o texto sem
  acento (#128).
* **Crédito presumido: o que a SEFAZ recusaria é dito antes.** Condição suspensiva (`cond_sus`) só no código 04 e só a
  partir de 2027 na CBS (1060) e de 2033 no IBS (1056); crédito do 04 acima do valor do produto (1107 e 1124); 04 sem
  `ind_bem_movel_usado` 1 (1323); resíduos com outro código (1322); os dois grupos de crédito presumido na NFC-e (1049 e
  1138); base ou percentual negativo. A condição suspensiva e a declaração valem pela data de emissão da nota (#128).
* **Cancelamento do evento de vínculo do pagamento (110300).** O pacote de esquemas PL_010i v1.03, de 21/12/2026, devolveu
  o 110300 à lista do 110001; sem isso a recusa seria indevida a partir de 08/03/2027 em homologação (#128).
* Na biblioteca: `CredPres` ganha `declaracao_pagamento` e `sem_acento`; `ItemIbsCbs`, `tem_dec_pag` e `falta_dec_pag`;
  novos `credpres::X_DEC_PAG` e `calculo::AVISO_SEM_DEC_PAG` (#128).

## 0.48.5 - 2026-12-22

* **A1 vencido não assina evento nem inutilização.** Com o certificado vencido, ou que ainda não começou a valer, o
  cancelamento, a carta de correção, o EPEC, a manifestação, os outros eventos e a inutilização são recusados antes de
  assinar, com a frase do que fazer, e nada sai (NFS-e, NF-e e NFC-e). Antes só a emissão conferia (#126).
* **IBS/CBS do item: campo opcional em branco vale como não informado.** Texto vazio valia zero: no biodiesel, o `ad_rem`
  em branco fazia o `v` informado sair 0,00; na tributação regular e no crédito presumido (`vbc`), zerava a alíquota ou a
  base. O `red_bc` só com espaços saía como redução de 0,00 (#126).
* **IBS/CBS do item: o valor que falta é recusado também na monofasia, no Simples (`trib_sn`) e na compra
  governamental.** Saía 0,00, sem aviso; agora a recusa diz o campo. O zero se informa (#126).

## 0.48.4 - 2026-12-21

* **Android: o formulário volta quando o sistema encerra o app em segundo plano.** Sair para copiar o CNPJ do cliente e
  voltar podia reabrir o app no Início, com tudo em branco. Agora voltam a tela, o que foi digitado e o desfecho do
  último pedido. A senha do certificado não é guardada. Se o app foi encerrado com um envio no ar, a tela Emitir avisa
  para conferir em Notas emitidas antes de emitir de novo (#123).
* **Android: não se sai da tela Emitir com o pedido no ar.** Reabrir a tela durante o envio trazia o formulário cheio, sem
  o desfecho, e um segundo toque em Emitir seria outra nota (#124).
* **Android: a nota de todo mês certa é marcada como feita.** A nota pendente só marca a mensal do mesmo mês, cliente,
  serviço e valor. Quem desiste de uma pendente volta à substituição ou à mensal que tinha aberto (#123, #124).

## 0.48.3 - 2026-12-21

* **IBS/CBS do item: campo em outra forma é recusado, não ignorado.** Em `itens[].ibscbs`, a marca mandada como número ou
  texto (`"ind_doacao": 1`) virava `false`, o `tp_amb` em texto virava produção, o grupo que não era objeto
  (`"cred_pres": "12"`) saía da conta e o valor que faltava num grupo (`estorno` só com `ibs`) saía 0,00, tudo sem
  aviso. Agora a leitura recusa com o nome do campo; o zero se informa. `tp_amb` e `ano_ref_*` aceitam também o inteiro
  em texto (#121).
* **IBS/CBS do item: o que é da nota, o item só repete.** `tp_amb`, `fin_nfe`, `tp_nf_debito`, `tp_nf_credito` e
  `ano_ref_*` no item valem o da nota quando ausentes, `null` ou vazios; contradizer é recusado. Antes valia o do item, e a
  nota de produção podia sair com a alíquota que só a homologação aceita (#121).
* **Alíquotas publicadas: a tabela mal escrita é recusada.** Ano fora de AAAA, campo desconhecido, texto vazio ou forma
  errada em `publicadas`, na NF-e e na prévia da NFS-e, eram ignorados e a conta usava o calendário embutido (ou zero).
  Na biblioteca: `aliquotas::publicadas_conferidas` (#121).

## 0.48.2 - 2026-12-21

* **Cadastros: ler, decidir e gravar dentro da trava da pasta.** O salvar e o marcar das notas mensais e o salvar de
  clientes e serviços do aplicativo liam o cadastro fora da trava do arquivo; outra cópia do motor, ou outro processo
  na mesma pasta, gravava no meio e a gravação seguinte desfazia a dela (a marca do mês feito se perdia). Novos
  `Conjunto::gravar_pela_lista` e `Conjunto::achar` na biblioteca do aplicativo; renomear uma nota mensal troca no
  lugar (#118).
* **NFS-e: A1 vencido não assina a DPS.** A emissão com o certificado vencido, ou que ainda não começou a valer, recusa
  antes de assinar, com a frase do que fazer, e nada vai à Sefin (a NF-e e a NFC-e já recusavam). O reenvio do XML já
  assinado segue (#119).

## 0.48.1 - 2026-12-21

* **NFS-e: a nota que a Sefin devolve incompleta não é dada como autorizada.** Na emissão e na consulta pela chave,
  a NFS-e sem a chave de 50 posições (ou com outra que não a `chaveAcesso` da resposta), sem o número, sem a data de
  processamento ou com a situação fora do `TStat` do XSD (100, 102, 103 e 107; na nota do leiaute 1.00, 100 a 103) fica
  pendente, com a chave para consultar, e não é guardada (#116).

## 0.48.0 - 2026-12-21

* **Stripe: a venda paga vira NFS-e (`POST /webhooks/stripe`).** Com `[stripe]` (modo `aguardar` ou `emitir`) e os dois
  segredos (`--stripe-segredo-env`, o do webhook; `--stripe-chave-env`, uma chave restrita de leitura; a `sk_` é
  recusada), o `rustnf serve` confere a assinatura do aviso, busca a sessão do Checkout com os itens e monta o pedido da
  NFS-e: o tomador do campo `cpfcnpj` do Checkout (conferido pelo dígito), o serviço do cadastro pelo metadata
  `rustnf_servico` (ou `servico_padrao`), o valor pago. Por padrão o pedido espera a confirmação de uma pessoa; com
  `emitir`, sai na hora, nos `[limites]`. O aviso repetido não vira segunda nota (chave de idempotência da sessão). O que
  falta vira pendência em `<pasta>/stripe/pendencias/` (`GET /stripe/pendencias`); pagamento de teste nunca vira nota de
  produção. Na biblioteca de aplicação: `rustnf_app::stripe::{assinatura, evento, nfse, api, pendencias}` (#108, #109,
  #110).
* **Stripe: os segredos no cofre do sistema (`rustnf stripe`).** `rustnf stripe guardar webhook|chave` (do stdin ou de
  `--valor-env`), `testar` (o que está guardado, nunca o valor, e a chave conferida no Stripe sem mudar nada; avisa a
  chave de teste com a NFS-e em produção e a de produção com a produção restrita) e `apagar`. O `rustnf serve` lê do
  cofre o que não vier por `--stripe-segredo-env`/`--stripe-chave-env`; a chave secreta (`sk_`, inclusive `sk_org_`) é
  recusada também no cofre. Na biblioteca de aplicação: `rustnf_app::stripe::cofre` (#111).
* **Programa para Windows: Configurações, Stripe.** O modo da ponte (desligada, aguardar a confirmação, emitir na hora), o
  serviço padrão e o campo do CPF/CNPJ no Checkout; os dois segredos em campos de senha que gravam só no cofre e só
  dizem se estão guardados; "Testar a chave no Stripe", com o aviso da conta de teste com a NFS-e em produção (e o
  inverso); e o passo a passo para ligar (#112).
* **Stripe: as vendas que esperam a pessoa.** `rustnf stripe pendencias` lista em JSON as vendas pagas que não viraram
  nota sozinhas; `--resolver stripe-<id>` tira a resolvida por fora, com a linha no registro (quem e qual venda). No
  programa para Windows, a aba **Vendas do Stripe** da tela Pedidos (com a ponte ligada ou com venda esperando): valor,
  quando foi paga, o que faltou, o código da venda com o botão de copiar e "Já resolvi" com confirmação. Na biblioteca
  de aplicação: `rustnf_app::stripe::pendencias::resolver` (#113).
* **A ponte do Stripe ainda não foi conferida contra uma conta do Stripe**, nem no modo teste: os testes usam avisos e
  respostas montados pela documentação do Stripe. Comece pelo modo `aguardar` e com a chave de teste.
* **Dependências:** p12-keystore 0.4.3, a que abre o certificado A1; conferida com um A1 de verdade: o mesmo
  certificado, a mesma chave e a senha errada recusada igual (#114).

## 0.47.0 - 2026-12-20

* **NCM: a tabela oficial embutida, com busca (`rustnf::ncm`).** A tabela da NCM do Portal Único Siscomex (vigente em
  20/12/2026, Resolução Gecex nº 948/2026) vai dentro do programa: busca pela descrição, sem acento, com a árvore de
  descrições do capítulo ao subitem, validação do código e vigência por data. `rustnf nfe ncm <palavras|código>`. A
  montagem da NF-e avisa (rejeição 778) quando o NCM não está na tabela ou não vale na data de emissão, sem recusar: a
  tabela envelhece e a SEFAZ decide (#100).
* **NCM e explicação do retorno da SEFAZ na API HTTP e no MCP.** `GET /nfe/ncm` e `GET /nfe/explicar/{cstat}`, sem
  token e sem rede, e as ferramentas `buscar_ncm` e `explicar_retorno_nfe` do MCP, com o mesmo JSON da linha de comando
  (#101).
* **Programa para Windows: "Buscar NCM".** No cartão do produto da Nova NF-e e na tela Produtos, a busca já abre com a
  descrição do produto, mostra todas as opções e só preenche o que a pessoa clica; embaixo do campo aparece o que o
  código é, ou por que ele não serve (#102).
* **Programa para Windows: "Buscar classificação" no produto da NF-e do emitente sem IE.** A `cClassTrib` se acha por
  palavras ou pelos primeiros dígitos, só com as classificações que valem na NF-e no dia; o campo diz o nome oficial do
  código ou por que ele não serve (fora da tabela, só de outro documento, fora de vigência) (#103).
* **NCM: a tabela atualizada pelo Portal Único.** `rustnf nfe ncm --atualizar` e "Atualizar a tabela" no diálogo Buscar
  NCM baixam a tabela do portal e, se for mais nova que a em uso, gravam em `tabelas/ncm.json` na pasta de notas; a
  linha de comando, a API, o MCP e o programa para Windows passam a usar a mais nova entre a baixada e a embutida. Na
  parada programada do portal (todo dia, 01:00-03:00), na resposta fora do formato ou sem data, nada muda. A gravação é
  atômica, sob a trava da pasta de notas também entre programas, e a tabela mais nova já gravada por outro programa
  fica. Na biblioteca: `ncm::embutida`, `ncm::usar_mais_nova` e `Tabela::mais_nova_que` (#104).
* **Reforma: a classificação sugerida pelo NCM (`reforma::anexos`).** Os itens dos anexos da LC 214/2025 que citam NCM
  (I, IV a XIII e XV), do texto compilado oficial do Planalto, com as exceções escritas em cada item; o Anexo XIV foi
  revogado pela LC 227/2026 e fica de fora. Cada anexo liga às `cClassTrib` da tabela oficial pelo campo `anexo`. No
  diálogo "Buscar classificação", na saída de `rustnf nfe ncm <código>` e no JSON do NCM (`lc214`, também na API e no
  MCP), o programa mostra o item da lei com o texto (as condições que o código não decide) e as classificações do
  anexo; a pessoa escolhe (#105).
* **NF-e: CRT 2 sem `tpRegimeIBSCBS` (exceção 4 da UB56-10/UB56-20, NT 2025.002 v1.60).** O emitente no Simples com
  excesso de sublimite e sem o regime do IBS/CBS emite com o pCBS zero da NT 2026.005 sem a recusa 1037; campo
  `ibscbs.crt2_sem_regime` no pedido, vindo do emitente com a tabela vigente na data de emissão (#99).
* **Dependências:** chrono, serde, roxmltree, getrandom, x509-cert, rand, hyper, hyper-util e tokio em versões de
  correção (#97).

## 0.46.0 - 2026-12-20

* **Configuração: `[reforma] inicio_cobranca` e `RUSTNF_INICIO_COBRANCA`.** O início da cobrança do IBS/CBS deixa de
  ser só da biblioteca: no `rustnf.toml` (ou na variável, que vence o arquivo), vale para a linha de comando, a API HTTP,
  o MCP e o programa para Windows (aplicado ao abrir e ao salvar a configuração). Sem a seção, 01/01/2027, o da LC
  214/2025. Valor que não seja o dia 1º de um mês de 2027 é recusado com a seção e o campo; o programa para Windows,
  que não tem o campo na tela, não abre a configuração até ele ser corrigido; a variável só com espaços vale como
  ausente. Na biblioteca, `reforma::calendario` ganha `conferir_inicio` e `ler_inicio` (#94).
* **Reforma: uma nota sai inteira por um início da cobrança só.** A troca do início vinda de outra thread no meio de uma
  operação não a muda mais: `calendario::com_inicio_fixo` fixa o início na thread durante a operação, e a montagem,
  a leitura do pedido e o `calcular` do programa se fixam sozinhos. A NF-e sai pelo início de quando o pedido foi lido
  (`Nota::inicio_cobranca`), mesmo que o do processo mude antes da montagem (#94).
* **Reforma: início da cobrança do IBS/CBS por data (`reforma::calendario`).** O motor seguia o calendário da transição
  pelo ano civil; agora segue o ano de regime de cada data, com o início da cobrança num lugar só: 1º/1/2027 pela LC
  214/2025. `definir_inicio_cobranca` troca o início para o processo inteiro (dia 1º de um mês de 2027; por exemplo, o
  1º/3/2027 da proposta de acordo nas ADIs 8.053 e 8.071, se o STF homologar): os meses de 2027 antes dele seguem as
  regras de 2026 em tudo (alíquotas de teste, PIS/COFINS exigidos, IBS/CBS fora do `vNFTot`, sem o redutor da compra
  governamental, bem de capital e o ano das notas referenciadas). A data mínima da perda (rejeição 1320) fica a do
  texto da NT, 01/01/2027. Com o início da lei, nada muda (#93).
* **NF-e: aviso dos valores comerciais no `infAdFisco` (NT 2026.010 v1.10, item 4.13).** Quando o DANFE imprime os
  valores com o IBS, a CBS e o IS (NF-e com `vNFTot` diferente do `vNF` e todo item no total), a montagem põe no
  `infAdFisco`, depois do texto do emitente, o aviso de que esses valores podem divergir dos campos do XML; o DANFE o
  reproduz nas informações complementares. Facultativo pela NT: o pedido desliga com `"aviso_valor_comercial": false`.
  O máximo de 2000 caracteres vale para o texto com o aviso (#92).
* **Pedido da NF-e: sim/não com outro valor é recusado.** `remover_acento`, `aviso_valor_comercial` e os
  `icms.partilha`/`icms.repasse` do item aceitam `true`/`false` ou o texto `"true"`/`"false"`; outro valor (`0`, `"nao"`)
  é recusado com o nome do campo. Antes virava o padrão sem aviso (`"remover_acento": "false"` tirava os acentos) (#92).

## 0.45.0 - 2026-12-19

* **DANFE no leiaute da NT 2026.010 v1.10.** O item com tributação monofásica do IBS e da CBS (`gIBSCBSMono`) imprime
  as bases, alíquotas e valores do grupo monofásico no lugar do IBS/CBS geral: na modalidade Ad Rem a base sai em
  quantidade e a alíquota em reais por unidade, sem `%`; retenção, retido anteriormente e diferença do biocombustível
  também. O Imposto Seletivo com alíquota específica (`adRemIS`) ganha linha própria com a quantidade e a unidade
  tributáveis, separada do percentual (#89).
* **DANFE: valores comerciais com os tributos (regra transitória da NT 2026.010 v1.10, itens 4.8 a 4.11).** Quando a
  nota soma o IBS, a CBS e o IS por fora do `vProd` (de 2027, `vNFTot` maior que o `vNF`), o preço unitário, o valor
  do item e os totais de frete, seguro, desconto e outras despesas saem já com os tributos, derivados do próprio XML;
  o valor total da nota e o do canhoto passam a ser o `vNFTot`. Bases, alíquotas e tributos continuam os do XML.
  Nota cujos tributos dos itens não fecham com `vNFTot - vNF`: valores do XML (#89).
* **DANFE (leiaute da Reforma): campos facultativos pela existência no XML.** Na linha que aparece, o campo sem
  informação fica em branco em vez de `0,00`; DIFAL, FCP da UF de destino e ICMS monofásico aparecem quando
  informados, mesmo zerados; a retenção da monofasia do IBS/CBS, só quando há (#89).
* **NF-e: a carta de correção do emitente sem inscrição estadual vai à SVRS.** A NT 2026.007 v1.11 (regra 1P10-40,
  rejeição 188) manda todo evento de autoria do contribuinte exclusivo do IBS/CBS à SVRS, salvo a série 890-919; a
  carta ia à SEFAZ da UF (#88).

## 0.44.0 - 2026-12-19

* **Programa para Windows: eventos de entrega no detalhe da NF-e.** A NF-e autorizada ganha "Comprovar a entrega"
  (imagem, nome e documento de quem recebeu, data e hora) e "Entrega não realizada" (imagem, motivo, justificativa
  no "outro motivo", número da tentativa). Com um evento valendo, o botão passa a cancelar ele. A imagem é escolhida
  pelo diálogo de arquivo, até 20 MB, e só o hash dela vai à SEFAZ; em produção, o envio exige a marcação do efeito
  fiscal (#85).
* **Imposto Seletivo no leiaute da NT 2026.013.** Na NT 2026.013 v1.00 (campos em produção em 02/02/2027) a base, a
  alíquota e o valor do IS passam para dentro do grupo `gIS`. O DANFE e o DANFC-e liam o leiaute anterior e
  imprimiriam o IS zerado; agora leem os dois. A biblioteca ganha `Imposto::seletivo_plano()`; a leitura trata o
  código da tributação regular do IS (`CSTRegIS`, `cClassTribRegIS`) como código e recusa a nota com o mesmo campo
  do IS dentro e fora do `gIS` (`ErroLeitura::SeletivoRepetido`) (#86).

## 0.43.0 - 2026-12-18

* **NF-e: eventos de entrega na API HTTP e no MCP.** O Comprovante de Entrega (110130), o Insucesso na Entrega (110192)
  e o cancelamento de cada um (110131 e 110193) chegam ao servidor, em `POST /nfe/entrega/comprovar`,
  `/nfe/entrega/insucesso` e `/nfe/entrega/cancelar`, e ao MCP, nas ferramentas `comprovar_entrega_nfe`,
  `registrar_insucesso_nfe` e `cancelar_entrega_nfe`. Passam pelo mesmo caminho dos outros eventos fiscais: com o token
  de preparar viram pedido aguardando, e só a confirmação de uma pessoa os registra. A imagem chega em `imagem_base64`
  e só o hash dela vai à SEFAZ. A prévia mostra o documento de quem recebeu mascarado e o tamanho da imagem, nunca a
  imagem. `entregue_em` e `tentativa_em` são obrigatórios no servidor (o pedido pode esperar a confirmação, e "agora"
  seria a hora dela). A imagem vazia ou fora do base64, a data fora do formato e a coordenada sozinha ou fora da faixa
  são recusadas antes de guardar o pedido e antes da rede (#83).

## 0.42.0 - 2026-12-18

* **NF-e: eventos de entrega (facultativos, do emitente).** Agora é possível registrar o Comprovante de Entrega
  (110130, NT 2021.001 v1.01, no Ambiente Nacional) e o Insucesso na Entrega (110192, NT 2023.005 v1.02, na SVRS), e
  cancelar cada um (110131 e 110193). A biblioteca tem `ClienteSefaz::comprovar_entrega`,
  `registrar_insucesso_entrega` e `cancelar_entrega`, e a linha de comando tem `rustnf nfe entrega comprovar |
  insucesso | cancelar`. A imagem da entrega (assinatura de quem recebeu, foto) não vai à SEFAZ, só o hash dela; quem
  guarda a imagem é a empresa. A pasta de notas dá a sequência, o evento que está valendo e o protocolo do cancelamento.
  Um segundo comprovante só sai depois de cancelar o primeiro (825). O cancelamento da NF-e com um evento de entrega
  valendo é recusado antes da rede (826): cancele o evento de entrega antes (#81).
* **Primeiro uso: como atualizar.** `docs/PRIMEIRO_USO.md` ganhou a seção "Atualizar para uma versão nova". A
  configuração e a senha do certificado ficam fora da pasta do programa, e a versão nova as encontra junto com a pasta
  das notas que você escolheu; a pasta do programa antigo só se apaga se a das notas não estiver dentro dela (#81).

## 0.41.0 - 2026-12-18

* **NF-e: pagamento antecipado no item (`gPagAntecipado`, NT 2025.002 v1.60).** O grupo de notas de antecipação de
  pagamento saiu do cabeçalho e foi para o item no pacote de esquemas PL_010i (produção desde 14/12/2026). O pedido
  ganha `itens[].pag_antecipado` (de 1 a 99 chaves de NF-e modelo 55), que sai em `det/gPagAntecipado/gRefNFe/refNFe`;
  a leitura devolve as chaves em `pagamento_antecipado` do item. As regras da SEFAZ para o grupo do item (chave válida,
  só modelo 55, sem repetir, nunca a própria nota, não junto com o do cabeçalho, NFC-e não leva; rejeições 1146 e
  1338 a 1342) valem desde já. O `pag_antecipado` do cabeçalho segue aceito até a 3ª onda da NT (26/04/2027 em
  produção, 29/03/2027 em homologação), quando a SEFAZ passa a recusá-lo (1290); a partir daí a montagem também
  recusa. A NFC-e com o do cabeçalho passa a ser recusada (1146). Lista de chaves com valor que não é texto passa a ser
  recusada com o nome do campo, em vez de ignorar o valor (#77).
* **Programa para Windows sobre o GPUI oficial.** O `rustnf-gui` passa ao gpui-kit 1.0.0, que usa o GPUI 0.3.0 oficial
  no lugar dos snapshots de pré-lançamento. As telas e o uso não mudam. Sete dependências sem mantenedor saem da
  árvore, junto com as exceções que o `deny.toml` mantinha para elas (#78).

## 0.40.3 - 2026-12-17

* **Programa para Windows: o número da DPS em envio fica reservado até o fim da tentativa.** O programa para Windows fixava o próximo número sem
  reservá-lo: a linha de comando, o HTTP ou o MCP na mesma pasta podiam emitir e confirmar o mesmo número antes do envio,
  e a Sefin devolvia a nota do outro como recuperada. Agora o número fica reservado enquanto a tentativa existir
  (enviando, pendente, pedindo a senha); a outra emissão pega o seguinte (#75).
* **`xmldsig::conferir` amarra a assinatura ao documento.** `SignedInfo` com mais de uma `Reference` é recusado (a 2ª
  ficava sem conferir). O elemento assinado tem de estar onde a assinatura fiscal o põe, e nenhum elemento de mesmo nome
  antes dele no documento, ou ao lado dele, pode ficar sem uma `Reference` de uma `Signature`: um `infDPS` estranho posto
  antes do assinado passava como conferido. O de mesmo nome mais adiante, em outro grupo (o `infEvento` do
  `retEvento`), segue aceito (#75).
* **`cert_a1::carregar` escolhe o titular pela chave.** Um .pfx com o vínculo no certificado da AC abria com a AC de
  titular; agora o titular é o certificado do mesmo módulo RSA da chave, como no `de_pem`. Arquivo comum não muda (#75).

## 0.40.2 - 2026-12-17

* **DPS com código de município de UF inexistente é recusada antes do envio.** O tipo `TSCodMunIBGE` do XSD só pede 7
  dígitos: um código como `9900000` passava na montagem, o fuso da emissão caía em Brasília e a Sefin recusava a DPS
  pelo município depois de transmitida. Agora o Id da DPS confere os 2 primeiros dígitos contra as 27 UFs do IBGE e
  recusa em `infDPS/cLocEmi`. Nenhuma nota com código válido muda (#73).

## 0.40.1 - 2026-12-17

* **Emissões simultâneas no mesmo programa não caem mais em "pasta bloqueada" com a pasta livre.** A trava da pasta de
  notas era tentada a cada 50 ms, por até 5 s: com vários pedidos ao mesmo tempo no mesmo processo (o servidor HTTP,
  por exemplo), quem esperava perdia a vez para quem chegava depois e podia esgotar o prazo com a pasta sendo solta a
  todo instante (`Bloqueada`). Agora os pedidos do mesmo processo esperam numa fila, por ordem de chegada, e só o
  primeiro disputa a trava do sistema com outros programas; o prazo de 5 s segue, contado da entrada na fila. Medido em
  8 emissões simultâneas reservando e confirmando o número da DPS: pior espera de 4,4 s para 0,37 s, sem nenhum
  `Bloqueada`. Sem mudança de API (#71).

## 0.40.0 - 2026-12-16

* **NFC-e autorizada com alerta (cStat 120) é autorizada.** A NT 2026.002 v1.11 criou o cStat 120, "Autorizado o uso
  da NF-e, com alerta" (de início só na NFC-e, também quando a nota sai fora do prazo). Ele caía como rejeição: a NFC-e
  valia na SEFAZ, mas ficava sem `nfeProc`, e o reenvio voltava 204/539. Agora é autorização no envio e na consulta pela
  chave, como o 100 e o 150. Os alertas do protocolo (`cMsg`/`xMsg`, até 5) vão na frase ("Alerta da SEFAZ (a nota vale;
  confira o que ela aponta): ..."), em `Resultado::alertas` e no JSON da linha de comando, do HTTP e do MCP (`alertas`,
  com `codigo` e `mensagem`). Biblioteca: `nfe::sefaz::resposta::Alerta`, `ProtNfe::alertas` e `Resultado::alertas`
  (novos); `cstat::AUTORIZADA` passa a ter 3 códigos (#69).
* **NFS-e: data de emissão e competência no fuso do emitente.** Sem `dhEmi` no pedido, a data de emissão e a competência
  padrão saíam sempre em -03:00. Agora saem no fuso do município emissor: AC -05:00; AM, RR, RO, MT e MS -04:00; o oeste
  do Amazonas no horário do Acre (-05:00, os 11 municípios que o TRE-AM lista e a base de fusos da IANA segue); Fernando
  de Noronha -02:00; o resto do país -03:00. O instante é o mesmo; muda o dia perto da meia-noite: antes, uma nota de Rio
  Branco às 23h30 de 31/12 saía com competência do ano seguinte (#68).
* **NFS-e: o `dhEvento` recua a folga do relógio.** O cancelamento e os outros eventos usam a mesma folga do `dhEmi`
  (`[sefin].folga_relogio_s`, padrão 60 s): a Sefin recusa evento com data posterior ao recebimento (E1843), e um
  relógio adiantado de poucos segundos bastava para a recusa (#68).
* **NF-e: ano padrão da inutilização no fuso da UF**, que nunca passa do ano atual (rejeição 453) (#68).
* **Android: salvar e apagar clientes e serviços um por vez.** Salvamentos simultâneos do mesmo documento criavam
  cadastros repetidos (#68).
* Biblioteca: `nfse::base::fuso_da_uf`, `fuso_da_sigla`, `fuso_do_municipio`, `agora_com_folga_no_municipio` e o
  campo `ClienteNfse::folga_relogio_s` (novos); `rustnf_app::certificado::{cliente, emissor, emissor_do_certificado}`
  recebem `folga_relogio_s` (#68).

## 0.39.2 - 2026-12-16

* **NFS-e: a nota emitida volta a ser recuperada quando a resposta se perde.** A consulta da DPS (`GET /dps/{id}`) ia
  com o Id inteiro (`DPS` + 42 números) e a Sefin Nacional responde 400 E2400 ("O ID da DPS deve conter 42 números"):
  depois de um tempo esgotado, de uma queda ou do E0014, a nota que saiu não era achada e a emissão terminava pedindo
  para consultar de novo (nenhuma segunda nota era emitida). Agora a rota leva os 42 números, como a Sefin pede
  (conferido na produção restrita); `rustnf consultar --dps` e a API seguem recebendo o Id inteiro.

## 0.39.1 - 2026-12-16

Consertos sobre a 0.39.0 (#63), cada um com teste.

* **Montagem da NF-e:** `vProd` negativo com muitos dígitos parava o programa (também na versão de entrega); agora é
  recusado pelo campo.
* **Dinheiro digitado ou colado (programa para Windows):** `.50` é R$ 0,50 (antes virava 50); texto só com ponto e
  agrupamento irregular (`12.3456`, `10.50.00`) é recusado na conversão (antes multiplicava o valor).
* **Chave de idempotência:** na NF-e, o registro da chave com a chave da nota danificada recusa em vez de emitir outra, e
  a pendente que não sai da pasta depois da falha da chave avisa para NÃO retomar; na NFS-e, a rejeitada tira o número da
  chave e a repetição não toma o número que outra nota usou no meio.
* **EPEC substituindo a nota sem resposta:** com a situação desconhecida na pasta, o vínculo é tentado e, se não grava,
  o aviso é o de NÃO retomar a pendente.
* **Eventos:** o evento achado na consulta sem `detEvento` legível fica sem resposta, nunca "registrado, recuperado".
* **Avisos que sumiam:** cancelamento fora do prazo com a pasta não atualizada mostra os dois avisos; o pedido do agente
  preso em execução no erro interno vem na mensagem; a atualização que muda a nota para cancelada sem gravar o XML do
  evento traz o aviso na própria mudança (`Mudanca.aviso`, novo).
* **Caixa e configuração:** o rascunho gravado antes do envio entra na ordem das gravações (a antiga não apaga a
  identidade da venda); a gravação descartada não apaga o aviso da mais nova; a identidade da venda ganha um contador;
  a configuração confere e grava sob a mesma trava.
* **NFS-e:** data com texto depois do dia que não é hora (`2026-12-15 lixo`, `2026-12-15T25:00`) é recusada.

## 0.39.0 - 2026-12-15

* **Chave de idempotência na emissão** (HTTP `Idempotency-Key`, MCP `chave_idempotencia`, `--chave-idempotencia` na
  linha de comando): o mesmo pedido repetido depois de um 504 ou de uma queda nunca vira segunda nota. A NFS-e sai com o
  mesmo número de DPS; a NF-e e a NFC-e já na pasta são recusadas com a chave de acesso; a repetição com a primeira no
  ar e a chave usada com outro pedido recebem 409 (`conflito`, `Erro::Conflito`, novo).
* **Pedido aguardando:** a falha tardia não desfaz o confirmado; a conclusão tardia vence a interrupção.
* **Montagem da NF-e (recusa antes da SEFAZ):** `vProd` diferente de `vUnCom` x `qCom` (629) ou de `vUnTrib` x `qTrib`
  (630) além de R$ 0,01; data de saída antes da emissão (506) ou mais de 30 dias antes dela (505); `pICMSInter` com mais
  de 2 casas; base do IBS/CBS ausente no CST que pede o grupo de tributos. Só o Latin-1 imprimível vai ao XML: aspas
  curvas e travessão viram os simples, o caractere de controle vira espaço e o resto vira `?`.
* **NFS-e:** valor com a terceira casa diferente de zero é recusado (antes arredondava); o XML compactado tem teto de
  20 MiB descompactado; data com texto depois do dia é recusada.
* **Limite do dia:** a nota conta no dia de Brasília (a nota das 23h30 de Manaus é do dia seguinte).
* **`RUSTNF_COFRE`:** valor desconhecido desliga o cofre (antes caía no cofre do sistema).
* **Linha de comando e servidor:** `--largura`/`--colunas` ilegível é erro de uso; `intervalo_ms` vai até 60000; CEP
  com UF de 2 letras; trava ocupada responde "pasta em uso" em vez de erro interno.
* **Programa para Windows:** não grava a configuração por cima da mudança de outro programa; CPF mascarado no detalhe da
  NFS-e recebida; prévia do ISS com até 4 casas na alíquota; pendência dos dois descontos somados acima do serviço;
  aviso na tela quando o rascunho do caixa não é guardado; DANFSe e "mostrar na pasta" não aparecem na nota trocada.
* **Pasta de notas:** a reindexação com o índice ilegível recupera a substituição e as tentativas da cópia anterior e
  guarda o ilegível como `indice.ilegivel.json`, sem apagar a cópia boa; carta de correção uma por vez por pasta.
* **DANFC-e:** formas de pagamento 20, 21 e 22 (IT 2024.002) com o nome.

## 0.38.0 - 2026-12-15

* **Mais de um programa na mesma pasta.** A trava da pasta passa a ser a trava do sistema (o processo que morre a solta;
  quem a segura não a perde). O número da DPS é escolhido e reservado sob ela, e o pedido que já traz o número o reserva
  (`NumeroEmUso` se outra emissão o segura); no pedido confirmado pelo agente, o número é gravado antes de ir à Sefin e
  a reserva vale até o fim da emissão. A busca dos documentos recebidos (NF-e e NFS-e) é uma por vez por interessado e
  ambiente, e o cursor gravado nunca volta.
* **Servidor HTTP:** o tempo limite responde 504 sem cortar a emissão que já começou (a mensagem manda conferir as
  notas antes de repetir); quem esperava a vez desiste no mesmo prazo; ao parar, o servidor espera as requisições em
  andamento.
* **Entrada da NF-e:** inteiro com tipo errado é recusado com o nome do campo; valor do pagamento, quantidade e valor
  unitário são obrigatórios; série e `tpEmis` fora do leiaute são recusados; texto acima do máximo é recusado; data da
  reforma com mês e dia validados.
* **Datas:** competência da NFS-e = dia do `dhEmi`; A1 vencido não assina; o programa para Windows refaz o dia de hoje
  na nota nova e no envio.
* **Erros que não ficam mais calados:** linha ilegível da trilha, pedido aguardando ilegível, valor ilegível no limite
  do dia e no MEI, XML do cancelamento que não grava, XML de evento ilegível na resposta da Sefin, faixas de NSU vencidas
  de todos os lotes, pasta ilegível na manifestação.
* **Outros:** nFat = número da NF-e no programa para Windows; aviso de nota sem resposta antes de enviar outra; saída
  `-o` da linha de comando gravada de forma atômica; DANFE e DANFSe imprimem "-" para valor ausente; evento da NFS-e
  com ambiente fora de 1|2 recusado; teto proporcional do MEI limitado ao anual; no app Android, valor com milhar lido
  certo, lembrete do dia mantido e falha ao guardar a senha sem fechar o app.
* **Aplicação (`rustnf-app`):** `ErroNotas::BuscaEmAndamento`, `BuscaExclusiva`, `busca_exclusiva` nas pastas de
  recebidos, `NumeroReservado::valer_durante`, `Notas::reservar_este` e `trilha::avisar_se_nao_gravou` (novos).

## 0.37.0 - 2026-12-14

* **NF-e: a data da perda no estorno de crédito e as regras do estorno na nota de perda em estoque (NT 2025.002 v1.60,
  schema PL_010i).**
  * O `gEstornoCred` do item aceita o `dPerda` (`estorno.d_perda` no pedido, AAAA-MM-DD), que sai como último filho do
    grupo. Data fora do formato ou dia que não existe: recusado no pedido. Antes do PL_010i (produção 14/12/2026,
    homologação 07/12/2026): rejeição 225 na montagem. Na NFC-e, que não emite a nota de débito 07: recusado na
    montagem (1319).
  * `conferir` da nota de débito 07 (perda em estoque), desde o PL_010i: estorno de crédito com `cClassTrib` que não o
    permite, como o 410029 (UB116-10, 1172; a exceção do débito 07 saiu na 2a onda); data da perda fora da nota de débito
    07 (UB118a-20, 1319), antes de 01/01/2027 (1320) ou depois do dia da emissão (1321). Na 3a onda (26/04/2027,
    homologação 29/03/2027), pela data: item sem estorno de crédito e sem ICMS (UB116-40, 1317) e estorno sem a data da
    perda (UB118a-10, 1318). Quem emite a nota de débito 07 a partir da 3a onda precisa mandar o `d_perda` em todo item
    com estorno.
  * Biblioteca: `reforma::calculo::EntradaItem::estorno_d_perda` e `ItemIbsCbs::d_perda` (campos públicos novos).
* **Entrada conferida antes da conta.** Número JSON com casas decimais e mais de 15 dígitos significativos é recusado
  (mande o valor como texto); valor fora do limite da conta é recusado; quantidade e valor unitário limitados aos dígitos
  do XSD; CPF/CNPJ do emitente, do destinatário e dos locais de retirada e entrega com o dígito verificador conferido na
  NF-e (207/401, 208/237, 512/540, 514/541); o limite do dia e o número da DPS são reservados no mesmo passo da
  conferência quando mais de um programa usa a pasta; o dia do limite e o ano da inutilização seguem o horário de
  Brasília; no app Android, um pedido à Receita por vez.

## 0.36.0 - 2026-12-14

* **NF-e: vários `DFeReferenciado` no item e o `indRefPerda` (NT 2025.002 v1.60, schema PL_010i).**
  * O item aceita de 0 a 99 documentos referenciados (`dfe_refs` no pedido: `[[chave, nItem ou null, indRefPerda ou
    null], ...]`), cada um com o indicador do tributo a estornar: 1 (IBS/CBS), 2 (ICMS) ou 3 (os dois). O `dfe_ref`
    antigo continua valendo para uma ocorrência; os dois no mesmo item são recusados.
  * Mais de um documento ou o indicador antes do PL_010i (produção 14/12/2026, homologação 07/12/2026): rejeição 225 na
    montagem. Mais de 99, indicador fora de 1 a 3 ou chave inválida em qualquer ocorrência: recusado na montagem.
  * `conferir` da nota de débito 07 (perda em estoque): mais de um documento fora dela (VC01-60, 1326), indicador fora
    dela (VC04-10, 1331), indicador sem o grupo IBSCBS (1333), com o `cClassTrib` 410029 (1334) ou sem o ICMS (1335),
    desde o PL_010i; a 3a onda (26/04/2027, homologação 29/03/2027) pela data: indicador ausente (1332), estorno de
    crédito sem referência de IBS/CBS (1327), item sem a referência do tributo que leva (1336 e 1337) e o item que
    referencia a própria nota (VC02-02, 1328). A duplicidade (VC02-20, 1072) deixa de valer no débito 07 na 2a onda
    (22/03/2027, homologação 22/02/2027).
  * As regras de antes contam cada ocorrência: modelo vedado (679), duplicidade (1072), mais de um documento (1130),
    NFC-e (708), referência na nota e no item ao mesmo tempo (1010).
  * A nota de débito 09 (retorno por recusa parcial na entrega) sem documento referenciado no item passa a constar do
    `conferir` (VC01-30, 1038), como o débito 03 e 04 e o crédito 06.
  * O ano do documento referenciado no item (exceção 2 da CBS monofásica ad valorem) vem da chave mais antiga do
    `dfe_refs` quando o pedido não o traz.
  * Biblioteca: `nfe::montagem::DfeRef` novo; `Item` da montagem ganha `dfe_refs` (campo público novo); vigência
    `nt2025_002.v1_60_onda2` em `nfe::vigencias`.

## 0.35.0 - 2026-12-14

* **CBS de 2027 na biblioteca (Resolução do Senado Federal n. 61/2026).** A alíquota de referência de 2027 (10,5%, CBS
  de 10,4% pelo art. 347 da LC 214/2025) passa a vir embutida: a nota e a prévia de 2027 sem `aliquotas` nem
  `publicadas` deixam de ser recusadas com `aliquota_nao_publicada`, e a montagem confere a CBS informada contra a de 10,4%
  (UB56-20, rejeição 1037). O número informado em `publicadas` ou no `[[aliquotas]]` do arquivo continua valendo, com
  aviso quando difere. 2028 segue sem número publicado.
  * `reforma::aliquotas::redutor_compra_gov`: o redutor da compra governamental de 2027 (39,7%, art. 2o da mesma
    resolução), para preencher o `pRedutor`; as exceções do parágrafo único do art. 472 ficam com quem compra.
  * O exemplo `rustnf.toml` deixa de trazer uma CBS de 2027 ilustrativa (8,8%), que agora sobreporia o número real: o
    exemplo passou para 2028.
* **NF-e: venda e revenda de bem de capital usado e o art. 408 (NT 2025.002 v1.60 e v1.61, schema PL_010i).**
  * **Bem móvel usado:** o item aceita o `indBemMovelUsado` (`ind_bem_movel_usado` no pedido): 1 (bem móvel usado,
    art. 171 da LC 214/2025), 2 (venda de bem de capital usado, art. 406) ou 3 (revenda, art. 407). O 1 libera o crédito
    presumido da operação com qualquer `cCredPres` onde o `cClassTrib` não o permite (UB120-20, exceção 1); sem a tag no
    item, a montagem recusa com a rejeição 1175, salvo se a exceção da Suframa também vale.
  * **Redução da base (`gRedBC`):** `ibscbs.red_bc` com `ibs` e/ou `cbs` põe o grupo logo depois do `vBC` e tira a
    redução da base só na conta do tributo (UB35-10, UB54-10 e UB67-10); o `vBC` da nota fica cheio. Conferidos: pelo
    menos um valor (1310), cada um até o `vBC` (1311 e 1312), só com o `indBemMovelUsado` 2 ou 3 (1308) e, com o
    `gIBSCBS`, o 2 e o 3 exigem o grupo (1309). Com diferimento o item é recusado: a NT tira o `vDif` da base cheia e o
    tributo da base reduzida, e as duas contas não fecham.
  * **`reforma::calculo::red_bc_art406`:** o valor da redução na venda pela lei (CBS para bem adquirido até 2026 e
    vendido de 2027 em diante; IBS de 2029 em diante, com o fator de 0,9 a 0,6 para a aquisição de 2029 a 2032). As
    condições do caput e o valor líquido da aquisição ficam com quem chama; na revenda vale a redução da nota de
    aquisição.
  * **Art. 408 (`ibscbs.ind_transicao_408`):** a tag sai depois do `pCBS` e aceita a CBS zero (UB56-10 e UB56-20,
    exceção 5); só na NF-e (1315) normal ou complementar (1316).
  * Os três só existem no schema PL_010i (produção 14/12/2026, homologação 07/12/2026): antes da data, rejeição 225 na
    montagem. A leitura guarda o `indTransicao408` como texto.
  * Biblioteca: `EntradaItem` ganha `bem_movel_usado`, `red_bc` (`RedBc`) e `ind_transicao_408`; `ItemIbsCbs` ganha
    `cred_pres_suframa`, `cred_pres_bem_movel`, `v_red_bc_ibs`, `v_red_bc_cbs`, `tem_red_bc` e `ind_transicao_408`;
    `Item` da montagem ganha `ind_bem_movel_usado`; `red_bc_art406` e `RedBcArt406` novos. A montagem passa a recusar o
    crédito presumido da exceção 2 (Suframa) quando a nota não traz o `ISUF` do emitente (1175).

## 0.34.0 - 2026-12-14

* **NF-e: eventos do 2o lote da NT 2026.011 (homologação 08/03/2027, produção 05/04/2027).** Antes da data do
  ambiente, os tipos novos são recusados na montagem, sem ir à SEFAZ, e os que já existiam saem no leiaute de hoje.
  * **10 eventos novos:** 112124 (tributo de bem não internalizado em área incentivada, com a retificação por item
    opcional), 112160 (notas de pagamento antecipado, de 1 a 99 chaves de NF-e por item), 211114 e 211118 (estorno do
    crédito presumido apropriado pela nota e pelo evento), 211144 (estorno do crédito de combustível), 211154 e 211158
    (estorno do crédito de bens e serviços apropriado por solicitação e automaticamente), 211170 (IBS na entrada em
    área incentivada; em produção só de 2029 em diante), 211180 (percentuais dos entes do consórcio, soma 100) e 211190
    (estorno de crédito genérico, com o motivo). Os estornos 211118, 211144 e 211154 levam o `idEvento` do evento
    estornado, conferido contra a chave (rejeição 1350) e o tipo (1351).
  * **O que muda nos que já existiam:** o 112130 leva a data da perda (`dPerda`), o `vIS` opcional e o estorno por nota
    de aquisição (`gEstornoCred`, com a chave); o 211124 leva a data da perda; o 211110 leva a declaração de pagamento
    ao fornecedor quando o `cCredPres` exige (1324 e 1325) e confere o crédito pela base vezes o percentual, com um
    centavo de folga (1358 e 1359); o 112110 aceita o destinatário na nota de entrada (em produção, de 2028 em diante);
    o 112150 fica entre a emissão e 3 meses dela (1154 e 1155); o 211140 e o 211144 com IBS zero até 2028 (1357); o
    cancelamento (110001) só aceita os 13 eventos da lista nova.
  * **NFC-e:** o 211150, o 211154 e o 211158 passam a valer também para a NFC-e, enviados à SVRS da NFC-e mesmo na UF
    que autoriza a própria NFC-e.
  * Biblioteca: `EventoRtc` ganha `tp_nf` (confere o autor pela nota de entrada ou de saída, rejeição 1347),
    `data_perda`, `id_evento`, `declaracao_pagamento`, `sem_acento` e `participacoes`; `ItemRtc` ganha os campos dos
    grupos novos; `EstornoCred`, `Participacao`, `modelo_aceito`, `LOTE2_NT2026_011`, `CANCELAVEIS_LOTE2`,
    `MODELO_65_LOTE2`, `ESTORNA`, `X_DEC_PAG` e a linha `nt2026_011.lote2` de `nfe::vigencias`.
* **Correção: eventos 212110 e 212120 voltam ao singular até o 2o lote da NT 2026.011.** Desde a 0.16.0 o
  `descEvento` ia no plural ("em Operações de Sucessão") a partir do PL_010i (14/12/2026 em produção). O cronograma da
  NT 2026.011 põe essa descrição no 2o lote: até 07/03/2027 em homologação e 04/04/2027 em produção vale "em Operação de
  Sucessão".

## 0.33.0 - 2026-12-14

* **NF-e: compra governamental de 2027-2028 pelo ente comprador (art. 473 da LC 214/2025, NT 2025.002 v1.60).**
  * Sem `aliquotas` no item, a alíquota da lei vai toda para o ente: União, IBS zero e CBS = IBS da UF + municipal +
    CBS; Estado e DF, o IBS inteiro na UF; Município, no municipal. Consórcio público e CGIBS seguem a regra geral.
  * Com `aliquotas`, são conferidas: a CBS da União pela UB56-20 exceção 6 (rejeição 1037, em vigor desde
    14/12/2026); o IBS pela UB18-20 (1313) e pela UB37-20 (1314) a partir da 3a onda (homologação 29/03/2027,
    produção 26/04/2027). Antes, a nota da União de 2027 com a CBS normal saía e voltava 1037.
  * O pedido JSON leva o `compra_gov.tp_ente` da nota ao item; a montagem recusa o item de 2027 em diante calculado
    com outro ente (campo `tpEnteGov`). O cálculo sem o ente avisa no item e não aplica nem confere o art. 473.
  * Biblioteca: `reforma::calculo::art473`, `ItemIbsCbs::tp_ente_gov` (campo novo), `compra_gov.tp_ente` na entrada
    do item e a linha `nt2025_002.v1_60_onda3` de `nfe::vigencias`.
* Build só com a feature `nfe` sem aviso de código não usado.

## 0.32.0 - 2026-12-14

* **NF-e: eventos do 1o lote da NT 2026.011 (homologação 11/01/2027, produção 18/01/2027).**
  * **211122, crédito de CBS na devolução de venda anterior a 2027** (art. 379 da LC 214/2025): um `gCreditoCBS` por
    item com o `vCredCBS`; quem registra é o emitente (nota de entrada) ou o destinatário (nota de saída). Vai ao
    Ambiente Nacional (`cOrgao` 91), não à SVRS, e o cancelamento dele (110001) também.
  * **211134, aceite de crédito por nota de débito:** só o destinatário, com o `indAceitacao`, na SVRS.
  * Antes da data do ambiente os dois são recusados na montagem, sem ir à SEFAZ, e também o cancelamento de um 211122.
  * Biblioteca: `nfe::sefaz::evento::autorizador_rtc` (onde o evento é autorizado), `LOTE1_NT2026_011`,
    `NO_AMBIENTE_NACIONAL` e a linha `nt2026_011.lote1` de `nfe::vigencias` (que a previsão de `rustnf nfe conferir
    --previsao` passa a mostrar em 18/01/2027).

## 0.31.0 - 2026-12-13

* **NF-e: inscrição estadual conferida pela UF.** A montagem confere o tamanho, a composição e o dígito verificador da
  IE do emitente (rejeição 209), do destinatário (210), do substituto tributário (211), do transportador (544) e dos
  locais de retirada e de entrega (971), pela regra de cada UF; antes só o tamanho era conferido e a SEFAZ recusava a
  nota. Zeros à esquerda não contam (MOC 7.00, nota (*2)); `ISENTO` passa. Biblioteca: módulo `ie` (`validar`,
  `valida`, `ErroIe`), pelos roteiros das 27 UF publicados no SINTEGRA, com a regra mais nova de Goiás e a IE de 9
  dígitos do Tocantins.
* **Programa para Windows: aviso da inscrição estadual.** Na seção NF-e das Configurações e no cadastro de cliente, a IE que não
  confere com a regra da UF ganha um aviso embaixo do campo, sem impedir salvar.

## 0.30.0 - 2026-12-13

* **App Android: notas de todo mês, com lembrete.** O cliente que paga todo mês fica numa nota mensal (cliente,
  serviço, valor ou "valor a confirmar" e o dia). O aviso chega no dia, no próximo dia útil (fora sábado, domingo e
  feriado nacional) sem passar do mês; tocar nele abre a nota preenchida para revisar e emitir. A nota do mês conta
  como feita quando sai por ali, quando a pessoa marca, ou quando o aparelho tem uma nota que vale para o mesmo cliente
  na competência do mês. "Repetir todo mês" numa nota emitida começa a nota mensal. Aplicação: cadastro `mensais.json`
  (`cadastros::Mensal`), módulo `mensal` (dia do lembrete, feriados nacionais, a nota do mês) e
  `Conjunto::obter` (cadastro de chave exata).

## 0.29.0 - 2026-12-12

* **App Android: município pelo nome e código de serviço por palavra.** "Procurar o município pelo nome" (sem acento,
  com a UF se quiser) e "Procurar o código pelo tipo de serviço" (Lista Nacional de Serviços); com o código completo, o
  nome da cidade ou a descrição oficial aparece embaixo do campo. Biblioteca: `danfse::municipio::procurar` e
  `nome_proprio`, `texto::sem_acento`.
* **App Android: máscaras.** CNPJ, CPF, código do serviço (`14.01.01`) e valor (`1.234,50`) enquanto se digita; o
  que vai para a nota continua só os dígitos.
* **App Android: cancelar e corrigir a nota.** Em "Notas emitidas", "Cancelar a nota" (motivo e justificativa; sem
  resposta da Sefin, "Conferir o cancelamento") e "Corrigir", que emite a nota substituta com os dados da antiga. A
  substituta mantém a competência da original e, quando a original é de MEI, não muda o valor nem o cliente
  identificado (regra E0061 da Sefin). Biblioteca: `nfse::MOTIVOS_SUBSTITUICAO`.
* **App Android: limite do MEI.** Na tela inicial, o faturamento do ano (pela competência das notas que valem no
  aparelho) contra o teto da LC 123/2006, art. 18-A, com os valores da LC 238/2026 para 2027 e 2028, e o aviso perto
  do teto e acima dele. Aplicação: módulo `mei` e `Notas::faturamento_do_ano`.
* **App Android: "Nova nota com estes dados" e "Enviar o mês ao contador"** (ZIP com os XML, os eventos e a lista).
* **App Android: competência pelo dia da emissão.** A competência vinha do relógio do aparelho e a data de emissão,
  do horário de Brasília: num fuso adiante, perto da meia-noite, a competência passava do dia da emissão e a nota era
  recusada (E0015). Agora é o dia da própria emissão.

## 0.28.1 - 2026-12-12

* **DANFSe Especial: informações complementares do item 3.4.1.** O Especial trazia também a obra, o código do evento,
  a inscrição imobiliária e a informação da administração municipal, que a NT 008 v1.03 só lista no DANFSe Padrão.
  Agora sai só com Inf. Cont., NFS-e Subst., Doc. Ref., Doc. Tec., Núm. Ped. e Item Ped., nessa ordem; o Padrão não
  muda.
* **DANFSe: texto do código 09 da atividade do Simples.** Aspas curvas e meia-risca, como no Anexo VI v1.04.02 da
  NT 009.

## 0.28.0 - 2026-12-12

* **DANFSe v2.1 (NT 008 v1.03).** O DANFSe Padrão passa ao modelo do Anexo I da v1.03: cabeçalho "DANFSe v2.1"; no
  prestador, a linha "Reg. Apur. Tributária pelo SN para IBS/CBS" e a opção 4 (Optante Pendente) do Simples; a linha
  "Código da Atividade do Simples Nacional", que some sem dado; o bloco SIMPLES NACIONAL (receita bruta e tributos do
  `gTribSN`), suprimido para quem não é optante; os rótulos novos dos ajustes da base de cálculo; Obra e Imóvel nas
  informações complementares no formato das notas 9 e 10, com o `xInfComp` abreviado primeiro; e a linha da Lei
  12.741 do Simples como "Alíquota no Simples Nacional". Os campos do Simples só aparecem quando a nota os traz.
* **DANFSe Especial v1.0 (NT 008 v1.03, seção 3).** As notas dos novos fatos geradores (código de tributação nacional
  99.02 a 99.05) saem no modelo do Anexo II: cabeçalho "DANFSe Especial v1.0" com "Operação Não Sujeita ao ISSQN",
  Fornecedor e Adquirente sem indicador municipal, sem o bloco do ISSQN, e os blocos de imóveis, bens móveis e
  operações de condomínios, suprimidos sem dado, com até 5 ou 10 registros e "(...)" quando há mais. O 99.01.01 segue
  no DANFSe Padrão.
* **DANFSe: destinatário no leiaute nt009.** No leiaute nt009 o destinatário (`dest`) e o `indDest` ficam no
  `infDPS`, e o DANFSe só lia o grupo do IBS/CBS: a nota saía com o destinatário "não identificado". Agora lê os dois
  caminhos e, sem destinatário com `indDest` 0, mostra a frase do item 2.3.2.

## 0.27.0 - 2026-12-12

* **Leitura da NF-e: todos os `DFeReferenciado` do item.** O pacote de esquemas PL_010i (NT 2025.002 v1.60, produção
  em 14/12/2026) aceita até 99 documentos referenciados por item, e a leitura trazia só o primeiro: uma nota recebida
  com mais de um perdia os demais sem aviso. Agora vêm todos, na ordem do XML. Na biblioteca, `Item::dfe_referenciado`
  passa de `Folhas` para `Vec<Folhas>` (no JSON da leitura, de objeto para lista; item sem o grupo = lista vazia).

## 0.26.0 - 2026-12-12

* **App Android: notas emitidas, PDF e envio.** A tela inicial ganha "Notas emitidas", com as notas do ambiente em uso
  (número, dia, cliente, valor e a situação quando não está autorizada). Tocar numa nota mostra o resumo e três ações:
  enviar o DANFSe em PDF (WhatsApp, e-mail ou outro app do celular), ver o PDF e enviar o XML para o contador. O PDF é
  gerado na hora pela biblioteca, com a marca d'água quando a nota foi cancelada ou substituída, e guardado ao lado do
  XML. A nota recém-autorizada traz as mesmas ações na tela de emissão. O arquivo vai para o outro app como uma cópia
  com nome legível (`NFS-e 25.pdf`), pelo `FileProvider`, que só enxerga essa cópia; o certificado e o resto da pasta
  privada ficam fora do alcance.
* **App Android: nota sem confirmação.** Quando a Sefin não responde (rede, indisponibilidade, consulta sem desfecho), o
  pedido fica congelado na pasta de notas do ambiente (`pendente.json`): o mesmo número de DPS, a mesma data e hora de
  emissão e os mesmos dados. A tela de emissão mostra o aviso com "Tentar de novo", que reenvia exatamente esse pedido
  (se a nota já existir na Sefin, ela volta, sem duplicar), e "Desistir desta nota", que pede confirmação e explica
  que a próxima nota usa o mesmo número. Enquanto a pendente existir, o formulário fica travado e outra nota não é
  emitida; a tela inicial também avisa. A nota autorizada ou rejeitada tira a pendente (a rejeitada não gasta o
  número); a recusa antes do envio não cria pendente.

## 0.25.0 - 2026-12-11

* **O app Android se chama Nota no Bolso.** O nome aparece no celular e na barra da tela inicial; o pacote
  (`io.github.admnwk.rustnf`) não muda, então a versão nova instala por cima da anterior sem perder nada.
* **App Android: cara própria.** Textos acentuados, saídos do código para `res/values/strings.xml`; ícone adaptativo
  (com a versão monocromática do Android 13+); cores próprias no claro e no escuro, também na janela antes de a tela
  desenhar; barra superior com o título da tela e a seta de voltar; cada passo da tela inicial mostra o número ou o
  visto de pronto. As mensagens que vêm do motor (certificado, retorno da Sefin) seguem como estão.
* **App Android: clientes e serviços salvos.** A nota autorizada salva o cliente e o serviço (caixa marcada por
  padrão), e a nota seguinte os escolhe numa lista com busca, sem digitar de novo; a lixeira tira da lista, depois de
  confirmar. É o cadastro de clientes e de serviços da camada de aplicação (`cadastros/clientes.json` e
  `servicos.json`), na pasta do app e fora da pasta de cada ambiente: o que foi salvo no teste segue na produção. O
  mesmo documento atualiza o cliente que já existe, e a mesma descrição com o mesmo código atualiza o serviço e o
  valor. Na lista, o CPF aparece mascarado.

## 0.24.0 - 2026-12-11

* **App Android para a NFS-e.** Tela em Kotlin com Jetpack Compose sobre a camada de aplicação do rustnf, compilada
  para o Android e ligada pelo UniFFI (crate nova `rustnf-ffi`, que não é publicada). O app cadastra a empresa (MEI,
  série e número da próxima nota, que só anda para a frente, produção restrita por padrão, pasta de notas separada por
  ambiente), importa o certificado A1 só se a senha o abre (a senha fica cifrada com AES-GCM por uma chave do Android
  Keystore; o arquivo, na pasta privada do app, sem cópia na nuvem nem na transferência entre aparelhos), testa a
  conexão com o SEFIN e emite a NFS-e. Quando a resposta da Sefin não vira mensagem, a tela mostra o detalhe técnico.
* **APK na release.** O fluxo de release monta o APK para celular (`arm64-v8a`), assinado com a chave do projeto, e o
  confere (`apksigner`, alinhamento de 16 KB); ele entra no `SHA256SUMS.txt` e no atestado de procedência como os
  outros arquivos. O CI monta o APK de depuração (celular e emulador) a cada envio.
* A versão do app (`versionName`, `versionCode`) sai da versão do workspace.

## 0.23.1 - 2026-12-11

* **NFS-e: certificado recusado na emissão não vira "a nota pode ter sido emitida".** O HTTP 401 ou 403 sem erro de
  negócio no envio da DPS quer dizer que o certificado foi barrado antes de a DPS chegar à Sefin: o resultado agora é a
  recusa ("nenhuma nota foi emitida"), sem a consulta da DPS, com a mesma frase do teste de conexão. Antes ficava
  pendente, pedindo para consultar ou reenviar.
* **NFS-e: o resultado sem confirmação traz os erros da Sefin.** Quando o envio volta com E0014 (série e número já
  usados) e a consulta da DPS não confirma nada, o pendente diz o E0014 e o motivo da consulta. Todo desfecho depois da
  consulta (a recusa por numeração e o pendente) leva os erros e os alertas da resposta do envio, e o HTTP 5xx com erros
  diz o código no motivo (`HTTP 500: E999 ...`).

## 0.23.0 - 2026-12-11

* **`rustnf notas totais --mes AAAA-MM`**: os totais do mês por modelo (notas de serviço, NF-e e NFC-e) e juntos, sem
  gravar nada, com a mesma seleção do pacote do mês (`--por emissao|competencia`, homologação, avisos) e a mesma frase;
  `--json` com as contagens e os valores. Aplicação: `Totais::para_json` e `SelecaoDoMes::totais_para_json` são novos.

* **NFS-e recebidas: começar numa data.** `rustnf recebidas sincronizar --desde AAAA-MM-DD` (e `"desde"` no
  `POST /recebidas/sincronizar` e em `sincronizar_nfse_recebidas`) pergunta ao ADN o primeiro NSU gerado para o titular
  nesse dia (`GET /DFe/PrimeiroNSU/{data}`) e começa a distribuição nele, sem baixar o histórico de antes. Só na primeira
  sincronização: com o cursor já andando é recusado (o cursor nunca volta); dia sem documento sai com a frase pedindo
  outro dia; a resposta traz `comeco`. Biblioteca: `ClienteNfse::primeiro_nsu` e o tipo `PrimeiroNsuAdn` são novos; a
  rota não leva `cnpjConsulta` (o Swagger dos contribuintes não tem o parâmetro). Sem prova no ADN real: só a
  especificação.

* **Cadastro de produtos da NF-e e da NFC-e.** O item do pedido pode ser só `{"produto": "cafe", "quantidade": "2"}`: o
  cadastro completa o código, a descrição, o NCM, o CFOP, a unidade, o valor unitário, o GTIN, o CEST, o cBenef, o EXTIPI e
  os grupos de ICMS (CST ou CSOSN, origem, alíquota), PIS e COFINS (CST, alíquota), só onde o item não traz; um grupo que o
  item traz é do item inteiro. O `ibscbs` do cadastro completa o CST e o cClassTrib do grupo que o item já traz com a base.
  Nenhum valor de imposto é calculado: a base e o valor seguem no item. A referência se resolve como a do cliente (código
  exato, depois parte da descrição) e nunca escolhe entre dois produtos: a recusa diz o item (`itens[2].produto: ...`) e
  nada é alterado. O resultado devolve `produtos` (`item`, `codigo`, `descricao`).
  * `rustnf produtos listar|mostrar|gravar|apagar|importar|exportar`, as rotas `/produtos` (só com emissão e o token) e as
    ferramentas MCP `listar_produtos`, `mostrar_produto`, `gravar_produto`, `apagar_produto` e `importar_produtos`; o
    schema de `itens[]` das ferramentas da NF-e e da NFC-e passa a descrever o `produto`.
  * Importação de planilha CSV (colunas como `icms.codigo`, `icms.orig`, `pis.cst`; vírgula decimal e NCM com pontos
    aceitos) ou JSON, tudo ou nada, e exportação que volta igual.
  * O GTIN do cadastro é conferido na entrada pelo dígito verificador e pelo prefixo GS1, com a mesma regra da montagem
    (611 e 882). Biblioteca: `nfe::montagem::conferir_gtin` é nova.
  * Campo `producao_propria` (fabricação própria ou revenda; só o programa para Windows o usa, para escolher o CFOP pelo destino) e
    `icms` só com a origem (`{"orig": 1}`): completa o grupo `icms` que o item traz sem `orig`, nunca o cria. No CSV, a
    coluna `producao_propria` vem por último (as colunas que já existiam não mudam de lugar).
* **Programa para Windows: um cadastro de produtos só.** A tela Produtos, a Nova NF-e e o Caixa passam a ler e gravar o cadastro comum
  (`cadastros/produtos.json`, o mesmo da linha de comando, da API e do MCP). O ICMS escolhido em palavras vira o CST ou o
  CSOSN do regime da `[nfe]` e volta igual; o que a tela não mostra (GTIN, cBenef, EXTIPI, IBS/CBS, alíquotas do PIS e da
  COFINS) não se perde ao editar; o produto sem código ganha o da descrição; o preço com mais de 2 casas aparece vazio em
  vez de arredondado. O `produtos.json` antigo do programa passa sozinho ao cadastro comum na primeira leitura (o que já está
  no cadastro comum vence; código com barra vira hífen, com aviso) e fica guardado como `produtos.json.migrado`.
* **O programa para Windows passa para o `gpui-kit` 0.13.0** (GPUI 0.3.16). As telas saem iguais. A janela agora abre de
  forma assíncrona: se não puder abrir, o programa diz isso e sai, como antes. Compilar o `rustnf-gui` pede o Rust 1.100
  (o mínimo do `gpui-kit` 0.13); a biblioteca, a aplicação e a linha de comando continuam no Rust 1.92.
* **Dependências:** `p12-keystore` 0.4.2 (no `.pfx` com dois itens de mesmo nome, os dois passam a ser lidos; o certificado
  A1 continua sendo a primeira chave com a cadeia, e a senha errada continua com a mesma frase) e `sha2` 0.11.3.
* **README e Primeiro uso:** o `rustnf-gui` passa a ser chamado de "programa para Windows" (antes, "janela" e "interface de
  desktop"); a seção "Interface de desktop" agora se chama "Programa para Windows". A linha do Estado sobre os documentos
  recebidos da NF-e dizia que não havia tela para eles; há desde a 0.6.0, na linha própria logo abaixo.

## 0.22.0 - 2026-12-10

* **NF-e e NFC-e: indicador do intermediador e grupo do intermediador (NT 2020.006, MOC 7.00 Anexo I).**
  * `ind_intermed` vazio passa a sair como `0` (sem intermediador ou site próprio) quando o `indPres` é 2, 3, 4 ou 9: a
    SEFAZ recusa a nota sem ele (434). Antes o pedido sem `ind_intermed` saía sem o campo. Com outro `indPres`, o
    `ind_intermed` informado é recusado na montagem (435); valor fora de 0 e 1 também.
  * Campo novo `inf_intermed` (`cnpj` e `id_cad_int_tran`): o grupo `infIntermed` da venda em site ou plataforma de
    terceiros, depois do `pag`. No modelo 55 a montagem recusa o `indIntermed` 1 sem o grupo (438) e o grupo sem o
    `indIntermed` 1 (439); em qualquer modelo, o CNPJ do intermediador inválido (440).
  * Biblioteca: o tipo `Intermediador` e o campo `Nota::inf_intermed` são novos.
* **NF-e e NFC-e: NT 2025.002 v1.61** (publicada em 09/12/2026, produção imediata; o esquema segue o PL_010i v1.02).
  * Devolução de tributo da CBS (`p_dev_cbs`, grupo `gCBS/gDevTrib`): a SEFAZ passou a recusá-la também na NF-e (UB62-10,
    1187), e a montagem a recusa com a explicação. O campo continua no pedido.
  * `cCredPres` que só se apropria pelo evento 211110 ("Apropria via NF" = 0 na tabela: 01, 02, 03, 08, 09 e 12) é
    recusado no item da nota (UB122-12, 1368), antes da conferência dos grupos do IBS e da CBS.
  * Emitente com inscrição na Suframa e `cCredPres` 07, 10, 11 ou 13: o crédito presumido da operação passa mesmo onde o
    cClassTrib não o permite (UB120-20, exceção 2). Campo novo `itens[].ibscbs.isuf_emit`, preenchido pelo `emit.isuf`
    quando ausente; a recusa do UB120-20 passa a dizer a rejeição (1175).
  * Calendário das NT: `nt2025_002.v1_61`.
* **NF-e e NFC-e: tabela de `cStat` com a NT 2025.002 v1.60 e v1.61.** Os 58 códigos de rejeição da v1.60 (1289 a
  1346: nota de débito bloqueada, identificação adicional do emitente e do destinatário, contranota de produtor rural, DPI,
  redução da base do IBS e da CBS, nota de perda em estoque, `DFeReferenciado`, antecipação de pagamento) e o 1368 da
  v1.61 passam a ter mensagem e classe; antes caíam em "código desconhecido". Sete códigos da própria NT com texto novo
  (1024, 1042, 1131, 1143, 1146, 1147 e 1194) trocam a mensagem e guardam a anterior em `outras`. O 1140 fica fora: a
  regra B34-10 saiu na v1.60.

## 0.21.0 - 2026-12-09

* **DANFC-e: os dois facultativos do Manual do DANFE NFC-e e QR Code 6.1.**
  * Tributos de cada item (item 3.1.2, figura 2C): com `Opcoes::tributos_por_item`, cada item ganha a linha
    "Meramente informativo" com a CBS, o IBS e o IS do item, e os totais da tributação monofásica do item, como vieram
    no XML (o tributo que o item não traz fica de fora). No ESC/POS e no PDF a linha quebra entre tributos, nunca no
    meio de um. Não sai no cupom resumido. Desligado por padrão; na aplicação, `[nfce] tributos_por_item`, na linha de
    comando `--tributos-por-item` e `--sem-tributos-por-item`, no HTTP e no MCP `tributos_por_item`, e na janela a
    chave "Tributos por item" da seção NFC-e das Configurações.
  * Preço anunciado (itens 3.1.2 e 3.1.3, figuras 2B e D): com `Opcoes::precos_anunciados` (tipo novo
    `PrecosAnunciados`), o cupom imprime o unitário de gôndola com o IBS, a CBS e o IS, o total do item (quantidade vezes
    esse unitário), e o frete, o seguro, as outras despesas e o desconto anunciados, no lugar dos valores do XML. O
    "Valor a Pagar" continua o do XML e a conta do cupom tem de fechar nele, no centavo; se não fecha, o cupom é recusado
    com a conta (`ErroDanfce::PrecosAnunciados`). Só na biblioteca: a aplicação não tem o preço de gôndola.
  * Biblioteca: `LinhaItem::tributos`, `Opcoes::tributos_por_item`, `Opcoes::precos_anunciados`, o tipo
    `PrecosAnunciados`, a variante `ErroDanfce::PrecosAnunciados` e a constante `MERAMENTE_INFORMATIVO` são novos.

## 0.20.0 - 2026-12-09

* **DANFC-e no Manual do DANFE NFC-e e QR Code 6.1** (Ato Técnico Conjunto 14, de 03/12/2026). O QR Code não muda.
  * Bloco "TRIBUTOS MERAMENTE INFORMATIVOS" logo depois das formas de pagamento e do troco, no PDF e no ESC/POS, também
    no cupom resumido: os totais de CBS, IBS da UF, IBS do município e IS do XML, e os da tributação monofásica. Cada
    linha sai só se o campo está no XML; nota sem `IBSCBSTot` nem `ISTot` sai sem o bloco.
  * "Valor a Pagar" sai sempre e é o `vNFTot` quando o XML o traz (antes: o `vNF`, e só com acréscimo ou desconto).
  * Biblioteca: `Totais::valor_a_pagar` passa de `Option<String>` a `String`; `Danfce::tributos_informativos`, o tipo
    `TributoInformativo` e as constantes `TITULO_TRIBUTOS_INFORMATIVOS` e `AVISO_TRIBUTOS_INFORMATIVOS` são novos.

## 0.19.1 - 2026-12-09

* **NFS-e: em produção, cada nota é consultada e cancelada no leiaute em que foi emitida.** Com a pasta de notas, a
  consulta, o cancelamento, os outros eventos e a conferência em lote de uma nota da pasta vão aos endpoints do leiaute
  dela (1.01 ou 1.02, lido do `versao` do XML guardado), qualquer que seja o `[sefin] leiaute` do momento. A emissão,
  a consulta da DPS e a nota que não está na pasta seguem a configuração. Na produção restrita nada muda (um endereço só).
  Na aplicação, `certificado::emissor` recebe a pasta de notas, e `certificado::emissor_do_certificado` e o módulo
  `por_leiaute` são novos.

## 0.19.0 - 2026-12-09

* **NFS-e: produção no leiaute 1.02, por escolha.** A Sefin Nacional publicou em 08/12/2026 os endpoints de produção do
  leiaute 1.02 (`https://sefin.nfse.gov.br/v2`, com as mesmas rotas), que correm junto com os atuais (1.01, NT 004).
  * `[sefin] leiaute = "nt009"` no `rustnf.toml` leva a produção ao 1.02: a DPS em `auto`, o pedido de evento e as
    consultas vão aos endpoints novos. O padrão (`auto`) segue no 1.01, como antes. Uma nota segue no leiaute em que foi
    emitida: consulte e cancele a nota 1.01 com o padrão, e a 1.02 com `nt009`.
  * Em produção, a DPS ou o pedido de evento da versão do outro endpoint é recusado antes do envio, com a mensagem de
    qual leiaute usar.
  * O ADN do contribuinte (NFS-e recebidas) não muda de endereço.
  * Biblioteca: `ClienteNfse::no_leiaute`, o campo `ClienteNfse::leiaute`, a constante `sefin::SEFIN_PRODUCAO_102` e o
    campo `eventos::DadosEvento::leiaute` (quem monta `DadosEvento` campo a campo, sem `..Default::default()`, precisa
    acrescentá-lo). Na aplicação, `certificado::cliente` e `certificado::emissor` recebem o leiaute.
* **NFS-e: a recusa da chave diz o erro de verdade.** Na chave do evento e na chave da nota substituída (E0042), a
  mensagem dizia "dígito verificador não confere" para qualquer erro da chave; agora diz qual: mês (AAMM), UF do
  município, ambiente gerador ou dígito verificador.
* **NFS-e: E0927.** No condomínio (99.05), sem o imóvel e com um `cIndOp` que não é de operação com imóvel, a DPS é
  recusada com a E0927 (Anexo I 1.02). Com o `cIndOp` do condomínio (020201, Anexo VIII v1.02.00), a E0932 cobra o imóvel antes.
* **NFS-e: leiaute 1.02 da NT 009 (Releases 1 a 3) na produção restrita.** Desde 08/12/2026 a produção restrita só recebe
  `versao="1.02"`. O leiaute `nt009` (o que o `auto` usa na produção restrita) passa a seguir o esquema de 08/12/2026:
  * a DPS e o pedido de evento da produção restrita saem com `versao="1.02"`; em produção nada muda (1.01, NT 004);
  * a chave da NFS-e aceita a série da DPS e o código alfanumérico de 4 posições antes do dígito verificador, na
    conferência da chave, nos eventos e nas notas referenciadas; em produção, o evento recusa a chave com letra nesse código;
  * a chave com CNPJ alfanumérico passa a aceitar letra na 12ª posição do CNPJ (antes, recusada por engano);
  * no condomínio (99.05), o `gDesconto` sai com a descrição antes do valor, e as regras usam os códigos do Anexo I 1.02:
    com o grupo IBS/CBS, o de condomínios passa a ser obrigatório no 99.05 (E0975), o tipo de cobrança não repete (E0977, exceto o 99), a descrição é
    obrigatória no 99 e no 999 (E0978, E0983), cada valor não passa do total (E0980, E0985, E0986, E0987), e o desconto da
    DPS precisa ser a soma dos `gDesconto` mesmo sem nenhum deles (E0456, E0457);
  * no máximo 10 ajustes por unidade do imóvel (`gAjusteBCLocImoveis`);
  * `tpOper` no `nt009`: obrigatório só na compra governamental (E0903) e permitido sem ela só nos itens 17.12 e 10.05 (E0904);
  * a leitura da NFS-e traz o representante do emitente (`representante_indicador`, `representante_documento`).

## 0.18.0 - 2026-12-08

* **NF-e: o restante da 1ª onda da NT 2025.002 v1.60** (produção em 14/12/2026, homologação desde 07/12/2026).
  * **Sem PIS e COFINS a partir de 2027.** A nota emitida de 2027 em diante não precisa mais dos grupos de PIS e
    COFINS (Q01-20 e S01-20, exceção 2). Até 2026, nada muda: rejeições 745 e 748.
  * **Alíquota da lei: novas notas dispensadas.** A nota complementar, a nota de crédito 01 e a nota de débito 04
    passam a ser dispensadas de seguir a alíquota fixada em lei (UB18-10, UB37-10 e UB56-20, exceção 2). A dispensa
    vale a partir da data da v1.60 no ambiente da nota.
  * **Homologação de 2026 aceita a alíquota de 2027.** Vale para o IBS da UF e o IBS municipal (0,05%, UB18-10 e
    UB37-10, exceção 3) e para a CBS de 2027 (UB56-10, exceção 6). Para a CBS, só quando o número de 2027 estiver
    publicado ou for informado em `publicadas`.
  * **CBS monofásica de 2027 em diante, pela nota referenciada.** Se a nota referencia NF-e ou NFC-e emitida antes
    de 2027, a CBS monofásica pode sair ad valorem, como em 2026 (UB95a-20 e UB100-10, exceções 1 e 2):
    * pelo cabeçalho (`refs_nfe`): na complementar, na devolução e no crédito 03;
    * pelo item (`dfe_ref`): na devolução, no crédito 06 e no débito 09.

    O ano sai da chave da nota referenciada. Na homologação de 2026, a CBS monofásica ad rem passa a ser aceita
    (exceção da UB95a-10).
  * **Biblioteca.** `reforma::calculo::EntradaItem` ganha `homologacao`, `ano_ref_cabecalho` e `ano_ref_item`. No
    pedido JSON do item, os campos são `tp_amb`, `ano_ref_cabecalho` e `ano_ref_item`; na NF-e, vêm da nota quando
    ausentes. Quem monta a `EntradaItem` campo a campo, sem `..EntradaItem::default()`, precisa acrescentá-los.

## 0.17.1 - 2026-12-08

* **NFS-e em produção volta ao leiaute da NT 004.** Desde 07/12/2026, o leiaute `auto` (o padrão) montava a DPS de
  produção no leiaute da NT 009 (Releases 1 e 2: `finNFSe` e `indDest` no `infDPS`). A notícia da SE/CGNFS-e
  atualizada em 07/12/2026 diz que a NT 009 entra em produção em 08/12/2026 só em endpoints NOVOS da Sefin Nacional e do
  ADN (leiaute 1.02, ainda não publicados). Os endpoints atuais, que o rustnf usa, seguem com o leiaute da NT 004 até uma
  Nota Técnica futura; a adequação sugerida vai até 01/01/2027. Agora o `auto` monta, em produção, o leiaute de
  produção em qualquer data; na produção restrita, nada muda (NT 009 desde 24/11/2026). Quem fixou `"leiaute": "nt009"`
  na DPS de produção deve voltar ao `auto` ou ao `producao`. `nfse::NT009_PRODUCAO_DESDE` passa a 08/12/2026 e não decide
  mais o `auto`. Os endpoints novos entram numa versão futura, quando forem publicados.

## 0.17.0 - 2026-12-08

* **Guia da emissão da NF-e e da NFC-e** (sem rede).
  * **`rustnf nfe explicar <cStat>`.** O comando mostra a mensagem oficial, o que houve com a nota, o que fazer e o passo
    seguinte (`corrigir`, `reenviar`, `consultar`, `aguardar`, `contingencia`, `encerrado` ou `concluido`), com a
    regra do MOC ou da NT. Com `--motivo`, ele lê o item (`[nItem:3]`) que veio no `xMotivo`.
  * **Códigos com orientação própria.** Os códigos de processamento e de denegação têm orientação própria, e algumas
    rejeições também: as que pedem outro caminho (duplicidade 204/539, certificado, prazo de cancelamento, consumo
    indevido 656) e as mais comuns na NFC-e. As demais rejeições recebem a orientação geral do MOC: a nota foi
    descartada e o número continua livre.
  * **Orientação no resultado em JSON.** O resultado em JSON do envio e da consulta (CLI, HTTP e MCP) traz a
    `orientacao` quando a nota não foi autorizada.
  * **`rustnf nfe conferir --previsao [DIAS]`** (padrão 60, máximo 400). Para cada data em que uma regra do calendário
    das Notas Técnicas começa a valer, e para a virada do ano, a nota é conferida na véspera e no próprio dia. O
    comando lista as recusas que ela ganha ou perde em cada data, no ambiente dela e em produção. Quando uma recusa
    para a conferência antes do fim (na montagem ou na NFC-e de varejo), o dia sai marcado como parcial
    (`Mudanca::parcial`, `"parcial"` no JSON) e nada é dado como resolvido nele. Na biblioteca:
    `nfe::montagem::previsao` e `nfe::orientacao`.
  * **Guia na janela.** Quando a SEFAZ recusa ou denega uma NF-e ou uma venda do caixa, a janela mostra o que houve,
    o que fazer, o produto e o campo onde corrigir e a regra de onde vem a orientação. Quando o caminho não é corrigir
    (consumo indevido, por exemplo), a janela não diz mais que o número continua livre. No passo "Conferir e enviar"
    da Nova NF-e, a janela avisa quando uma regra que entra nos próximos 60 dias vai recusar a nota.
  * **Orientação com acentos.** Os textos da orientação (`dados/nfe_orientacao.json` e a orientação geral de cada
    classe) passaram a ter acentos, na janela e no `rustnf nfe explicar`.
* **README e primeiro uso.** O README abre com o caminho de quem só quer baixar o programa e emitir, as novidades da
  versão e a tabela das regras novas com a data de produção de cada uma; o "Estado" parte por parte fica recolhido. O
  passo a passo pela janela, do download à produção, está em `docs/PRIMEIRO_USO.md`.

## 0.16.1 - 2026-12-08

* **NF-e: regras da 1ª onda da NT 2025.002 v1.60** (produção em 14/12/2026, homologação desde 07/12/2026).
  * **Pagamento e troco contra o `vNFTot`** (YA03-10/865, YA03-20/866, YA09-10/869). Quando a nota leva o `vNFTot`
    (total com IBS/CBS/IS), a conferência mede o pagamento e o troco contra ele, não mais contra o `vNF`. Em 2026 os
    dois valem o mesmo; a partir de 2027 o troco calculado pelo `vNF` seria a rejeição 869.
  * **Sem folga de um centavo.** O `conferir` aceitava 1 centavo de diferença no troco e no pagamento a mais; agora a
    conta é exata, como na SEFAZ.
  * **NFC-e com pagamento menor que o total** (865) entra no `conferir`, fora as notas com meio de pagamento 90 (sem
    pagamento) ou 91 (pagamento posterior).
  * **Compra governamental:** a regra BB02-10 (rejeição 1008, alíquota dos outros entes zerada de 2027 em diante)
    saiu da NT; a montagem não recusa mais por ela.
  * **Perda em estoque (débito 07)** aceita também o cClassTrib 410029 (operação só com ICMS, sem estorno de
    crédito) a partir da vigência (UB14-70). A UB116-20 passa a exigir o estorno de crédito só pelo cClassTrib.

## 0.16.0 - 2026-12-07

* **NF-e: NT 2025.002 v1.60 e pacote de esquemas PL_010i** (produção em 14/12/2026, homologação até 07/12/2026). A
  data que decide é a do `dhEmi` no fuso da UF, no ambiente da nota.
  * **`competApur` na transferência de crédito (CST 800).** O esquema novo abre o `gTransfCred` com o `competApur`
    (AAAA-MM), obrigatório. O pedido ganha `itens[].ibscbs.transf_cred.compet_apur`. A partir da vigência a montagem
    recusa a nota sem ele; antes dela recusa a nota com ele, porque o esquema antigo não o conhece (nos dois casos
    seria a rejeição 225).
  * **Nota de débito do tipo 09 (retorno por recusa parcial na entrega, emitida pelo destinatário).** Aceita a partir
    da vigência do PL_010i. Ela só aceita CFOP de devolução (I08-140, rejeição 327; I08-141 para o MEI), entra na
    exceção 1 da B25-80 (grupos de tributo clássico) e na exceção 2 da UB18-10, UB37-10 e UB56-20 (alíquota da lei).
  * **Nota de débito dos tipos 03 e 08 bloqueada** (B25.1-30, rejeição 1289) a partir da vigência.
  * **Eventos 212110 e 212120:** a partir da vigência o `descEvento` vai no plural ("em Operações de Sucessão"), como
    o esquema novo exige.
  * **Cancelamento de evento (110001):** a lista de eventos canceláveis passa a incluir também os tipos novos do
    pacote PL_010i (112124, 112160, 211122, 211158, 211170, 211190, 412150 e 412154). Nenhum tipo antigo é recusado
    aqui; a NT 2026.011 não diz quando a SEFAZ troca a lista.
  * Biblioteca: `reforma::calculo::EntradaItem.transf_cred` passa de `Option<ParTxt>` a `Option<AjusteCompet>`
    (`compet_apur` vazio = sem o `competApur`). Quem monta o item campo a campo troca o tipo.
* **Dependências:** `serde_json` 1.0.157, com a correção dos avisos RUSTSEC-2026-0649 (`RawValue` lido de um mapa
  sem validar o JSON) e RUSTSEC-2026-0650 (estouro de pilha ao ler `Value` de entrada não confiável).

## 0.15.1 - 2026-12-06

* **Emitente sem inscrição estadual na Nova NF-e da janela.** Com a inscrição estadual vazia em Configurações (seção
  NF-e), o assistente monta cada produto sem ICMS e com o grupo IBS/CBS (classificação `000001`, tributação integral,
  trocável nos detalhes fiscais do produto), deixa de perguntar o ICMS e o DIFAL e explica o porquê. O campo da inscrição
  deixa de ser obrigatório na tela e a mensagem de erro não manda mais escrever ISENTO para quem não tem inscrição. Na
  0.15.0 a biblioteca já aceitava esse emitente, mas a janela montava o ICMS em todo produto (rejeição 161).
* **SEFAZ do emitente sem inscrição estadual: a SVRS.** Pela NT 2026.007 v1.11 só a SVRS autoriza a NF-e desse
  emitente (C17-11; a SEFAZ da UF rejeita com 166) e os eventos dele vão à SVRS (1P10-40, 188), salvo a série 890-919.
  `sefaz::Config` ganha `sem_ie` (a aplicação o liga quando `[nfe].ie` está vazia): autorização, consulta, status,
  cancelamento, carta de correção e inutilização vão à SVRS. O cliente recusa antes da rede a nota sem IE num cliente
  comum, a nota com IE num cliente `sem_ie`, a SVC para esse emitente e a NFC-e sem IE até 2032 (C17-42). Até aqui a
  nota sem IE ia à SEFAZ da UF. Quem monta o `sefaz::Config` campo a campo, sem o `Config::novo`, acrescenta
  `sem_ie: false`.
* **CBS e IBS no resumo do passo "Conferir e enviar" da Nova NF-e.** O resumo mostrava só os impostos do `ICMSTot`;
  agora lista também a CBS e o IBS do `IBSCBSTot` da nota montada (só os que têm valor), antes dos tributos aproximados.

## 0.15.0 - 2026-12-06

* **Data de previsão de entrega na NF-e (B10a `dPrevEntrega`).** O pedido ganha `previsao_entrega` (`AAAA-MM-DD`), que
  vai no `ide` logo depois do `dhSaiEnt`. Pelo Decreto 12.955/2026, art. 11, § 8, na redação do Decreto 13.194/2026,
  é a data do fornecimento do bem. A montagem recusa antes da SEFAZ, na ordem da NT 2025.002 v1.53: NFC-e (1153), mais
  de 3 meses da saída ou, sem ela, da emissão (1154), data anterior a ela (1155), finalidade fora de 1 e 4 (1156) e frete
  1, 4 ou 9 (1157). Depois vem o teto de 90 dias da emissão do § 10, I; vale a conta mais curta.
* **Simples Nacional na NF-e pela data da NT 2026.005.** A tabela da seção 2.3 (Simples sem regime regular sem
  `gIBSCBS` e com `gTribSN`, `gCBS` zerado no CRT 2, MEI sem o grupo IBSCBS) passa a valer só a partir da produção do
  pacote PL_010h no ambiente da nota: 14/12/2026 em produção, pela NT 2026.005 v1.01 (Portal Nacional da NF-e,
  02/12/2026); 26/10/2026 em homologação. Antes disso, em produção, o item segue a NT 2025.002: `gIBSCBS` pelo CST e
  sem `gTribSN`. Até aqui a montagem recusava o `gIBSCBS` do CRT 1 sem `tpRegimeIBSCBS` em qualquer data, e o `gTribSN`
  ainda não existe no schema de produção: o Simples só conseguia emitir sem o grupo IBSCBS.
* **Logotipo do DANFE com teto de 2048 pixels por lado.** O PNG só é decodificado quando o PDF é fechado, e a
  decodificação reserva a imagem inteira de uma vez: um arquivo de poucos bytes que declare 60000 x 60000 pixels pedia
  dezenas de gigabytes. O tamanho agora é lido do cabeçalho e, acima de 2048 pixels em qualquer lado, `danfe::pdf`
  devolve `ErroDanfe::Pdf` antes de decodificar. Na caixa do logotipo (26 mm), 2048 pixels passam de 2000 dpi.
* **Emitente sem inscrição estadual na NF-e (NT 2026.007 v1.11, produção 16/11/2026).** Sem `emit/IE`, o emitente é
  contribuinte exclusivo do IBS/CBS. Até aqui a montagem omitia a IE mas cobrava o ICMS do item (1002): não havia
  caminho. Agora o item da NF-e sem IE dispensa o ICMS (B25-90, exceção 2) e é recusado com ICMS, `vICMSPrevisto` ou
  `ICMSUFDest` (N01-10, 161; a devolução e a nota de crédito 03 seguem levando) e sem `IBSCBS` (UB12-11, 162); o DIFAL
  (694) não se cobra. No emitente: CNPJ obrigatório (C17-43, 157), sem IEST (C18-50, 158), IE só com zeros recusada
  (C17-20, 209) e NFC-e sem IE recusada até 2032 (C17-42, 156). A tabela de CFOP permitidos (I08-191) e a autorização
  só na SVRS ficam com a autorizadora.

## 0.14.0 - 2026-12-03

* **DANFSe: linha da Lei 12.741 pelo grupo do `totTrib`.** O formato sai do grupo que veio no XML (NT 008 v1.02, item
  2.4.5, notas 10 e 12), não mais de "algum valor maior que zero": `pTotTribSN` imprime "Simples Nacional: 6,00%;";
  percentuais ou valores zerados saem como percentuais ou reais; `indTotTrib` ou `totTrib` ausente saem com traço
  ("Federais: -; Estaduais: -; Municipais: -;"), em vez de "R$ 0,00" que o XML não afirma.
* **Evento 112150 (data de previsão de entrega).** `EventoRtc` ganha `emissao_nota` e `previsao_anterior`, opcionais.
  Informados, o evento confere o Decreto 12.955/2026, art. 11, § 10, na redação do Decreto 13.194/2026: a nova data vai
  até 90 dias da emissão (I) e a prorrogação só sai até a data prevista antes da alteração (II). Sem eles, nada muda.
* **NFS-e cancelada no pacote do mês.** O cancelamento passa a guardar o XML do evento registrado ao lado da nota
  (`<chave>-101101-1.xml`), seja pelo pedido, pela conferência na janela ou por "Conferir situação na Sefin" /
  `rustnf notas atualizar` (que também busca o evento das notas canceladas antes desta versão). No pacote, a NFS-e
  cancelada vai com o evento, como a NF-e; a cancelada sem o evento guardado vai só na lista (`notas.csv`), sem o XML,
  para quem lê os XML não contar a nota como receita. `rustnf notas reindexar` reconhece o evento e devolve a nota a
  cancelada mesmo sem o índice anterior.
* **Homologação fora do pacote do mês.** Nota de homologação (sem valor fiscal) de um modelo configurado em produção
  não entra no pacote (nem XML, nem lista, nem totais). Com o modelo configurado em teste, ela entra, com aviso.
  O pacote ganha um `LEIA-ME.txt` quando há o que avisar; a linha de comando e a janela mostram os mesmos avisos.
* **Acento separado da letra.** Texto colado com o acento em forma decomposta (Unicode NFD, comum em texto vindo do
  macOS) virava `?` no XML da NF-e e da NFC-e e não era achado na busca de notas. Agora é recomposto
  (`rustnf::texto::composto`).
* **Ponto de milhar.** Valor como `10.000` no limite da configuração ou no pedido era lido como R$ 10,00; ponto
  seguido de 3 dígitos (sem vírgula) passa a ser recusado, com a mensagem pedindo o valor sem ponto de milhar.
* **NCM de oito zeros** é recusado na montagem da NF-e/NFC-e (rejeição 778), apontando o `00` do item de serviço ou
  sem produto (MOC 7.00, Anexo I, I05-10/I05-20).
* **Retomada da NF-e:** a pasta de notas que não grava o resultado de uma nota vira aviso daquela nota; as outras
  pendentes, as substituídas e as em EPEC continuam.
* **Erro de JSON inválido** deixa de repetir o valor que veio no pedido (que pode ser um CPF): fica o tipo, o campo e a
  posição. Vale para a API, o MCP, a linha de comando e a importação de cadastros.
* **CEP:** a resposta é lida até 64 KiB e redirecionamento não é seguido; com o ViaCEP fora do ar, o 404 da BrasilAPI
  vira "serviço indisponível" em vez de "CEP não encontrado".

## 0.13.0 - 2026-12-02

* **Pacote do mês para o contador.** `rustnf notas exportar --mes AAAA-MM --zip ARQUIVO` e o botão "Pacote do mês para o
  contador" das telas Notas, NF-e e NFC-e gravam UM `.zip` com os XML autorizados, os eventos que a pasta guarda e a lista
  (`notas.csv`) de cada modelo do mês, de forma atômica. A NFS-e vai pela **competência** do serviço (lida do XML guardado, sem
  campo novo no índice); a NF-e e a NFC-e, pela data de emissão. `--por competencia|emissao` escolhe a data da NFS-e (padrão:
  `emissao` com `--para`, como antes, e `competencia` com `--zip`). Dependência nova no `rustnf-app`: `zip` 9.9.0 (MIT), só com a
  compressão deflate sobre o `flate2` que o projeto já usa.
* **Totais acima da lista.** As telas das NFS-e, NF-e e NFC-e mostram uma linha com a quantidade, o valor autorizado e o
  cancelado do que está na lista (`12 notas · R$ 3.959,40 autorizadas · 1 cancelada (R$ 120,00)`), em decimal exato. O mesmo
  fecho aparece na saída de `rustnf notas exportar` e `rustnf nfe notas exportar`.
* **Nota fora da soma pelo motivo.** Na linha de totais, a nota que não entra em soma nenhuma aparece pelo motivo, só o que
  existe na tela: "1 substituída fora da soma" na NFS-e, "1 denegada e 2 sem resposta fora da soma" na NF-e e na NFC-e.
* **Plural certo** em todas as frases: "1 nota", "3 notas", nunca "nota(s)". Vale para a linha de comando (`notas exportar`,
  `reindexar`, `notas atualizar`, `aguardando limpar`, importação de cadastros), as mensagens das filas de distribuição (DF-e e ADN),
  a retomada da NF-e, o aviso de vencimento do certificado e a janela (contingência, itens do detalhe da NF-e, "Exportar a
  lista"). A biblioteca ganha `rustnf::texto::{plural, quantas}`.
* **README**: seção "Telas" com oito telas da interface de desktop, nos temas claro e escuro.

## 0.12.0 - 2026-12-02

* **A janela passa para o `gpui-kit` 0.12.0.** Nada muda para quem usa; a árvore de dependências perde o `rustybuzz` (sem
  mantenedor) e ganha o `xxhash-rust` (licença BSL-1.0, permitida no `deny.toml`).
* **O aviso ao lado de "Buscar endereço pelo CEP" quebra a linha em vez de ser cortado** na Nova nota (e no formulário de
  cliente, quando a janela é estreita).
* **NFS-e, leiaute `nt009`: o grupo de condomínios (subitem 99.05).** `IbsCbs.condominio` monta `condominios` com o vencimento
  original (`dVencOrig`), de 1 a 20 cobranças (`gCobranca`, cada uma com até 20 detalhamentos) e até 10 descontos (`gDesconto`),
  na posição do esquema da produção restrita de 24/11/2026. O Anexo I ainda não tem o grupo: as recusas seguem a documentação do
  esquema (grupo só no 99.05, tipo do detalhamento conforme o tipo da cobrança, descrição só nos tipos 99 e 999, soma das
  cobranças igual ao `vServ`, soma dos detalhamentos igual à cobrança, soma dos descontos por tipo igual ao desconto da DPS) e
  dizem isso na mensagem. No leiaute de produção o grupo é recusado.
* **Dica para a recusa E0207** (CPF do tomador fora do cadastro da Receita na competência; a Sefin confere a base real também na
  produção restrita, então CPF de teste é recusado).
* **A janela cuida dos cadastros de clientes e de serviços.** A tela "Clientes e serviços" (duas abas, busca, formulário com o erro do cadastro ao lado do campo, apagar com confirmação, importar com a conferência antes e exportar) usa os mesmos cadastros da linha de comando, do servidor e do `rustnf mcp`. Na Nova nota, "Escolher cliente" e "Escolher serviço"; na Nova NF-e, "Escolher cliente"; "Guardar como cliente" e "Guardar como serviço" abrem o formulário preenchido. Na demonstração, `--cadastros normal|vazio`.
* **O pedido por referência e a janela aplicam o serviço cadastrado pela mesma função** (`referencias::pedido_do_servico`), e a alíquota do ISS segue a ordem pedido, serviço cadastrado, emitente (antes o padrão do emitente chegava primeiro quando o pedido trazia `valores`). Nova `Conjunto::prever_importacao`: o que uma importação faria, sem gravar.
* **A janela confirma e recusa os pedidos do assistente.** A tela "Pedidos do assistente" lê a mesma pasta de notas que o servidor e o
  `rustnf mcp`: a lista (o que espera primeiro, busca, o número no menu e uma linha no Início), o detalhe com a prévia e o
  ambiente em destaque, Confirmar (diálogo com a frase do que vai acontecer, senha do certificado se preciso, passos e desfecho em
  palavras; uma segunda pergunta para o que passa do limite), Recusar com motivo obrigatório e o Registro do mês. Quem confirma
  pela janela deixa `face` `janela` no registro; as linhas antigas continuam valendo. Na demonstração, `--aguardando normal|vazio`.
* **Mensagens de limite com acento e milhar, e a previa da NF-e e da NFC-e com o emitente.** "Esta nota é de R$ 1.500,00 e o limite é R$ 1.000,00" (e as frases de recusa do pedido aguardando) saem com acento, na janela, no HTTP e no MCP; os códigos de erro não mudam. A previa da NF-e e da NFC-e traz o bloco `emitente` (nome e documento mascarado) pela configuração quando o pedido não o traz, como a emissão faz.
* **O caminho que executa um pedido confirmado desceu para a camada de aplicação** (`rustnf_app::agente`): o catálogo de ações, a
  prévia, os limites, a confirmação, a recusa e o registro de cada passo. A linha de comando, o servidor HTTP e MCP e a janela
  confirmam pelo mesmo código; nada mudou para quem usa a API ou o MCP.

* **`rustnf mcp`: o servidor MCP local por stdio, para os aplicativos de IA de desktop.** O aplicativo abre o processo e
  conversa por `stdin` e `stdout` (uma mensagem JSON-RPC por linha, registro em `stderr`, o fim do `stdin` encerra com 0), com as
  mesmas ferramentas do `POST /mcp` e as duas revisões do protocolo (2026-07-28 por `_meta` em cada mensagem, 2025-11-25 por
  `initialize`). Sem token: sem `--permitir-emissao` só as ferramentas livres; com ela, `--perfil leitura|preparar|emitir`, e o
  padrão é `preparar` (o agente prepara, a pessoa confirma por `rustnf aguardando confirmar`); `emitir` só quando escrito.
  `--token-env` e `--senha-stdin` são recusados com a explicação. O registro de quem pediu ganhou o campo `transporte`
  (`http` ou `stdio`), sem quebrar as linhas já gravadas. O núcleo do protocolo foi separado do transporte HTTP. Testado com o MCP
  Inspector 2.17.0 e com o SDK de Python 2.3.0 e 1.30.0 (tabela no README).
* **`GET` e `DELETE` em `/mcp` respondem 405 com qualquer token.** Com a emissão ligada voltavam 401 ou 403, e o cliente MCP
  oficial abre o `GET` logo depois do `initialize`.

## 0.11.0 - 2026-12-01

* **Agente de IA com confirmação humana, perfis de token, limites e registro.** O agente pede, o programa devolve a prévia e só uma
  pessoa confirma o efeito fiscal. *Perfis:* `--token-env` (`emitir`, tudo, direto, como sempre), `--token-preparar-env` e
  `--token-leitura-env` (opcionais, cada um com valor próprio; sem segredo no arquivo). Cada ferramenta MCP e cada rota HTTP tem uma
  classe (`livre`, `leitura`, `cadastro`, `efeito`); `tools/list` mostra só o que o perfil alcança; fora do perfil, HTTP 403 em
  palavras. *Pedidos aguardando* (`<pasta>/aguardando/<id>.json`): com o token de preparar, emitir, cancelar, registrar evento, corrigir,
  inutilizar, retomar pendentes e manifestar conferem o pedido, guardam os argumentos já resolvidos e devolvem a prévia (documento
  mascarado, tributos que a conferência calcula, avisos de limite) com o `id`; `rustnf aguardando listar|mostrar|confirmar|recusar|limpar` e
  `GET /aguardando`, `POST /aguardando/{id}/confirmar|recusar` (só o token de emitir); confirmar executa pelo mesmo caminho da emissão
  direta, uma vez só, mesmo em paralelo; validade `[agente] validade_horas`. *Limites* (`[limites]`): valor por nota, valor e quantidade
  no dia (as canceladas contam), conferidos ao preparar e de novo ao confirmar; `--acima-do-limite` na confirmação pela linha de
  comando; a emissão direta pela linha de comando não tem limite. *Registro* (`<pasta>/trilha/AAAA-MM.jsonl`, `rustnf trilha`,
  `GET /trilha`): quem pediu o que, com o solicitante declarado, sem token, documento inteiro nem XML; se o registro não grava, o
  efeito não acontece. O perfil `emitir` faz tudo exatamente como antes.
* **Cadastros de clientes e de serviços, para pedir a nota só pelo apelido e pelo código.** Dois arquivos na pasta de notas,
  `cadastros/clientes.json` e `cadastros/servicos.json` (gravação atômica, com a trava da pasta; arquivo torto é erro e nunca é
  reescrito). O cliente tem apelido (único, sem diferença de maiúsculas e de acentos), CPF/CNPJ conferido pelo dígito
  verificador, nome, inscrições, endereço, e-mail e telefone (e NIF, para o cliente do exterior na NFS-e); o serviço tem
  código, descrição, código de tributação nacional, NBS, tributação municipal, alíquota do ISSQN, grupo IBS/CBS e valor padrão.
  Listar (com busca), mostrar, criar, trocar, apagar, importar (CSV com `;` ou `,`, com ou sem BOM, e JSON; tudo ou nada, com
  `--substituir`) e exportar (CSV e JSON; o que se exporta se importa de volta igual) na linha de comando (`rustnf clientes ...`
  e `rustnf servicos ...`), na API HTTP (`/clientes` e `/servicos`) e no MCP (dez ferramentas, `listar_clientes`,
  `gravar_cliente`, `importar_clientes` e as do serviço). Os cadastros só existem com a pasta de notas e, no servidor, só com
  a emissão ligada e o Bearer, que vale também para ler (têm CPF e endereço de pessoas). **O pedido por referência:** a
  emissão e a conferência da NFS-e aceitam `"cliente": "padaria"` e `"servico": "revisao"` (e `"cliente"` na NF-e e na
  NFC-e); o cadastro completa só o que o pedido não traz, `tomador` ou `dest` junto de `cliente` é recusado e o campo de nome
  errado continua recusado. O programa nunca adivinha: a referência se resolve pelo apelido exato, pelo documento e pelo
  nome que contém o texto, e a que casa com mais de um cadastro (ou com nenhum) é recusada, listando os candidatos com o
  documento mascarado. O resultado devolve o `cliente` e o `servico` usados. As instruções do MCP dizem ao agente o fluxo
  (procurar, cadastrar, conferir, emitir). Fica para depois o cadastro de produtos da NF-e e da NFC-e.
* **Correção no DANFSe: CST e cClassTrib do IBS/CBS no leiaute da NT 009.** No leiaute novo (NT 009 v1.01, item 2.16) os dois
  ficam direto em `IBSCBS/valores/trib` e o `gIBSCBS` passa a opcional; o DANFSe só os procurava em `trib/gIBSCBS` e a nota
  nesse leiaute (inclusive a que o próprio rustnf emite) saía com "-" no campo "CST / cClassTrib". Agora lê nos dois leiautes,
  com ou sem prefixo de namespace.
* **Correção no DANFSe: finalidade, deduções e exclusões no leiaute da NT 009.** A finalidade é lida em `infDPS/finNFSe`
  (item 2.2), com os textos novos "NFS-e de crédito" e "NFS-e de débito", e continua lida no `IBSCBS` da nota no leiaute
  anterior. "Total Deduções/Reduções" do ISSQN passa a ser `vAjusteBCISSQN + vCalcAjusteBCISSQN` (item 2.3) e, no leiaute
  anterior, `vDR` ou, na dedução por percentual ou por documentos, `vCalcDR` (antes saía "-"). "Exclusões e Reduções da Base
  de Cálculo" do IBS/CBS lê `vCalcAjusteBCIBSCBS` e `vCalcAjusteBCLocImoveis` e deixa de somar a dedução do ISSQN, que a base
  do IBS/CBS não desconta (fórmula do `vBC` no esquema); assim o campo fecha com a base impressa.
* **Correções no DANFSe pela NT 008 e pelo leiaute.** "Ambiente Gerador" passa a ser a descrição do `ambGer` no leiaute
  ("Prefeitura" ou "Sistema Nacional da NFS-e"); antes saía como produção/homologação, que é o "Tipo de Ambiente". O bloco
  PRESTADOR / FORNECEDOR vem de `infDPS/prest` quando quem emite é o tomador ou o intermediário (`tpEmit` 2 ou 3); antes
  repetia o emitente e o prestador não aparecia. NIF sai sem máscara de CPF/CNPJ e o código postal do exterior sem máscara de
  CEP. "Inf. A. T. Mun.:" lê o `xOutInf` da NFS-e, único lugar onde ele existe. O regime de apuração do Simples ganha a
  opção 3, e o benefício municipal sai com a descrição da opção, sem os marcadores do leiaute (`'ppBM'`, `'vInfoBM'`,
  `'aliqDifBM'`).

## 0.10.0 - 2026-11-29

* **Interface: as NFS-e recebidas na janela.** Em Notas, a opção **Serviços (recebidas)** (lembrada como as outras) lista as
  notas de serviço que o ADN guarda em nome da empresa, com a data e a competência, a outra parte, o valor, o papel
  (Contratado, Em seu nome, Intermediário) e a situação (autorizada, cancelada, substituída), a busca por nome, documento,
  número e chave e o filtro por papel. **Buscar notas novas** diz em palavras o que veio (notas novas, nada novo, a espera com o
  horário, certificado recusado, recusa do ADN, sem resposta, documento que não abriu e ficou em `outros`) e, durante a espera
  de uma hora, desliga o botão e mostra até que horas; a tela mostra a última busca. O **aviso da numeração** (DPS emitida em
  seu nome por outro sistema com número igual ou maior que o próximo) vem antes de tudo, com o que fazer e o botão "Continuar do
  número N", que pergunta e ajusta a numeração. O detalhe e o **DANFSe** (com a marca de cancelada ou de substituída) usam as
  mesmas peças do detalhe da NFS-e emitida. Os rótulos do seletor de Notas ficam mais curtos ("NF-e (mercadoria)", "NFC-e (cupom)") para as cinco opções caberem na linha. O cabeçalho das colunas, o "lendo a pasta", a linha da última busca, o painel do
  detalhe e o aviso com botão agora são peças compartilhadas com as NF-e recebidas (nada mudou na tela delas). A aplicação
  ganha `recebidas::numeracao_fora` (o aviso da numeração lido da pasta, sem sincronizar). A demonstração ganha o ADN de
  mentira (`--nfse-recebidas normal|espera|vazio`): o cliente real da biblioteca sobre um transporte de teste. Só lê: nenhum
  evento é registrado.

* **NFS-e recebidas: `rustnf recebidas`, a API HTTP e o MCP.** A camada de aplicação (`rustnf_app::recebidas`) sincroniza a
  fila do titular do certificado e guarda, na pasta `recebidas/` da pasta de notas (separada das emitidas), cada NFS-e e cada
  evento em `<AAAA>/<MM>/`, o que não tem chave válida ou não abriu em `outros/`, o índice e o cursor. Os documentos e o
  índice são gravados antes do cursor (uma queda repete o lote, sem duplicar nem pular NSU); depois do "nenhum documento" a
  chamada seguinte não vai à rede por uma hora. O cancelamento (101101, 105102, 105104 e 305101) põe a nota recebida como
  cancelada ou substituída, nunca volta atrás, vale mesmo quando chega antes da nota e acompanha a nota da pasta de emitidas
  pelo mesmo caminho do `notas atualizar`. A nota que o titular emitiu por outro meio, com a série do `[emitente]` e um número
  de DPS que a pasta não conhece, gera um aviso (E0014); a numeração não é alterada. Linha de comando
  `rustnf recebidas sincronizar | listar | mostrar | cursor | danfse` (`--json`, `--csv`, filtro por papel, situação,
  competência e texto), `POST /recebidas/sincronizar`, `GET /recebidas`, `GET /recebidas/{chave}` e `GET /recebidas/cursor`
  (só com `--permitir-emissao` e o Bearer) e as ferramentas `sincronizar_nfse_recebidas`, `listar_nfse_recebidas` e
  `mostrar_nfse_recebida` do MCP. Só lê: nenhum evento é registrado no ADN. O trait `Emissor` ganha `titular` e
  `sincronizar_recebidas` (com implementação padrão que diz que o emissor não lê o ADN).
* **NFS-e recebidas: a biblioteca lê a distribuição de DF-e do ADN (rota dos contribuintes).** Novo módulo `nfse::adn`
  (feature `sefin`): `ClienteNfse::distribuir` pede um lote, `sincronizar` lê a fila do titular do certificado a partir de
  um cursor que a aplicação guarda (`CursorAdn`: último NSU, espera de uma hora depois do "nenhum documento" e lacunas), e
  `sincronizar_gravando` entrega os documentos e o cursor novo juntos, a cada lote. Cada documento vem aberto (GZip e
  Base64, simples ou duplo, com limite de tamanho) e lido como NFS-e, com o papel do titular (emitente, tomador ou
  intermediário), ou como evento; o que não abre ou não lê volta cru, nunca descartado. O que o cursor já cobria não é
  entregue de novo, buraco no meio do lote vira lacuna buscada pelo NSU exato, e rejeição, certificado recusado e falha de
  rede não mexem no cursor. Só o titular do certificado é consultado (`cnpjConsulta` com o documento do próprio certificado, sem procuração). `ClienteNfse` ganha `adn` (a base, `com_adn` para um servidor de teste
  local) e `relogio`; `Nfse` ganha `intermediario_documento`.
* **NF-e: a consulta de uma nota cancelada sai com o código 3, e não 4.** A resposta "cancelada" (cStat 101 ou 151) caía
  no "sem resposta da SEFAZ", que diz que a nota pode ter sido autorizada e manda consultar de novo. Agora é uma
  resposta firme, como a denegada; a pasta de notas continua sendo posta em dia.
* **NFS-e: a consulta pela chave diz quando a nota está cancelada.** A Sefin devolve a nota cancelada como achada (o XML
  não muda): `rustnf consultar --chave`, a API HTTP e o MCP passam a conferir o evento de cancelamento (101101 e o de substituição, 105102) e o JSON
  ganha `cancelada` (`true`, `false` ou `null` quando não deu para saber); na cancelada, a frase diz isso.
* NF-e e NFC-e: a inscrição estadual do emitente aceita `ISENTO`, como o esquema da NF-e (`TIe`), na configuração e na
  tela de Configurações (letra a letra). O EPEC continua pedindo a inscrição em dígitos.
* NFS-e: a recusa da Sefin não repete mais o mesmo código duas vezes na mensagem.

## 0.9.0 - 2026-11-29

* **NFS-e e NF-e: a conexão com a Sefin Nacional e com as SEFAZ que pedem o certificado depois do pedido passa a
  funcionar.** O servidor da Sefin Nacional (produção restrita) e os das SEFAZ de SP, MT e da SVAN só pedem o certificado
  do cliente por renegociação TLS 1.2, depois que o pedido HTTP chega, e o cliente anterior (`rustls`) não renegocia: a
  conexão caía como "falha de transporte" ou "a SEFAZ não respondeu agora". O cliente HTTPS com o certificado A1 passa a
  usar o OpenSSL compilado dentro do binário (sem DLL e sem nada instalado). A chave continua só na memória do processo:
  não vai para arquivo nem para o repositório de chaves do sistema. TLS 1.3 quando o servidor aceitar, no mínimo 1.2.
* **NFS-e: a consulta do evento e a conferência de nota cancelada leem a resposta que a Sefin devolve.** O `GET
  /nfse/{chave}/eventos/{tipo}/{sequência}` traz o evento numa lista `eventos`, com o XML em `arquivoXml` (GZip e Base64
  dentro de mais um Base64), e não em `eventoXmlGZipB64`: a consulta do evento falhava com "HTTP 200" e a nota
  cancelada não aparecia como cancelada. A forma antiga continua aceita.
* Primeiro teste com certificado A1 real (ICP-Brasil), sem efeito fiscal: NFS-e autorizada, cancelada e com o evento
  consultado na produção restrita da Sefin Nacional; NF-e autorizada, cancelada e consultada na homologação de uma SEFAZ;
  status do serviço na homologação de oito UF. A seção Estado do README diz o que ficou provado e o que não.
* O certificado do cliente recusado pelo servidor no TLS 1.3 (o alerta chega depois do handshake) passa a ser dito como
  tal, e não como "falha de transporte". `http://` continua aceito só para `127.0.0.1` e `localhost` (servidor de teste local).
* Proxy: o cliente HTTPS segue `HTTPS_PROXY` (ou `ALL_PROXY`) por túnel CONNECT, com usuário e senha opcionais na URL
  (autenticação Basic), e `NO_PROXY`. Proxy que pede usuário e senha diz isso na mensagem (HTTP 407).
* Mensagens de falha de TLS dizem o motivo (servidor não confiável, conexão recusada) e lembram que proxy ou antivírus que
  abre o HTTPS derruba o certificado do cliente.
* `nfse::sefin::TransporteReqwest` e `nfe::sefaz::TransporteReqwest` viram `TransporteHttps`; o nome antigo continua
  como apelido obsoleto.
* Compilar a partir do fonte passa a pedir Perl e um compilador C (o OpenSSL é compilado junto na primeira vez).

## 0.8.0 - 2026-11-29

* **NFS-e, o leiaute muda sozinho em 07/12/2026.** O `leiaute` da DPS ganhou o valor `auto`, que passa a ser o padrão: a DPS
  sai no leiaute que o ambiente recebe no dia da montagem, o `nt009` (Releases 1 e 2 da NT 009) na produção restrita desde
  24/11/2026 e em produção a partir de 07/12/2026, pelo cronograma do Portal da NFS-e; antes dessas datas, o de produção.
  Quem informa `producao` ou `nt009` continua com o leiaute fixo. Recusa por campo do outro leiaute avisa que o leiaute veio do
  dia. Novos `nfse::montar_no_dia`, `nfse::leiaute_no_dia`, `LEIAUTE_AUTO` e as datas `NT009_PRODUCAO_DESDE` e
  `NT009_PRODUCAO_RESTRITA_DESDE`; `LEIAUTES` tem os três valores. MCP: `auto` no `leiaute` do pedido da DPS.

## 0.7.0 - 2026-11-28

* Interface de desktop, NF-e recebidas: **em janela baixa, a caixa da justificativa aparece inteira** ao escolher "a operação
  não foi realizada". A caixa de várias linhas, ao ganhar o foco, só pedia para mostrar a linha do cursor, e o diálogo rolava até
  essa primeira linha caber; agora o campo inteiro (rótulo, caixa, contador e erro) pede para aparecer quando o foco chega.
* **NFS-e, leiaute `nt009` no Release 2 da NT 009.** A produção restrita da Sefin Nacional passou ao Release 2 em 24/11/2026,
  e a DPS do leiaute `nt009` de antes (esquema de 20/10/2026) deixou de passar no esquema novo. Conferido com o esquema e o Anexo I
  de 24/11/2026: `indDest` e `dest` saem do grupo `IBSCBS` e vão para o `infDPS`, logo depois do tomador, e o `indDest` é
  obrigatório mesmo sem o grupo (vai `0`); o comércio exterior troca `vServMoeda`, `nDI` e `nRE` por `nFatura`, `vFatura`, `nDUIMP`
  (15 posições), `nDUE` (14) e `nContCambio`, e o modo de prestação ganha o 5 (consumo no país e no exterior ao mesmo tempo); o
  evento ganha o município (`atvEvento/cMun`, só nos subitens 12.13 e 17.10); e o ajuste da base ganha o valor do comércio exterior
  (`vAjusteBCIBSCBSComExt`, que pode ser negativo). Regras novas antes do envio: E0352, E0354 e E0356 (declaração única de
  importação e de exportação), E0390 e E0392 (evento obrigatório também no 17.10), E0393 e E0394 (município do evento), E0424 (o
  valor recebido não vai mais na DPS), E0500 e E0501 (ajuste do comércio exterior), E0908 e E0910 (destinatário). O E0425 antigo
  (valor recebido menor que o do serviço) não vale no `nt009`: lá o código é outra regra, que depende do ISSQN calculado e fica com
  a Sefin. O leiaute de produção não muda. A leitura da NFS-e traz `versao_calculadora` (`verCalcIBSCBS`). Os 12 XML de
  contrato do `nt009` foram passados ao esquema novo fora da biblioteca e conferidos nele; os casos do Release 2 estão em
  `tests/casos/nfse_nt009_r2.json`. Pelo cronograma publicado, os Releases 1 a 3 entram em produção em 07/12/2026.
* Interface de desktop, NF-e e Caixa (NFC-e): **o pagamento por Pix passa a levar o grupo `card` com `tpIntegra` 2**, como o
  cartão já levava. O MOC 7.00 (Anexo I, regra YA04a-20, rejeição 391, aplicada a critério de cada UF) cita só o cartão, mas o
  esquema PL_010h v1.03 descreve o `card` como grupo de cartões, Pix e outros pagamentos eletrônicos, e o grupo é opcional nele:
  mandá-lo no Pix não é recusado pelo esquema e evita a rejeição 391 na UF que a aplica ao Pix (houve relato público dessa
  rejeição para Pix sem o grupo em homologação). Dinheiro, cheque e boleto continuam sem o grupo. Pela linha de comando, pela
  API e pelo MCP nada muda: o `cartao` vai no pedido quando quem o monta o informa.
* **O EPEC no lugar de uma NF-e que ficou sem resposta**, na aplicação, na linha de comando (`rustnf nfe epec --substitui
  <chave>`), na API (`substitui` no corpo de `POST /nfe/epec`) e no MCP (`registrar_epec`). Antes de escrever, li o item 2.3.3 do
  Manual de Contingência da NF-e (MOC 7.00, Anexo III) e o 3.3.1 da Visão Geral: a nota pendente de retorno recebe **nova
  numeração** para sair em contingência, então o EPEC continua com o próximo número livre (o código de antes já estava certo) e o
  que faltava era ligar as duas notas. A nota sem resposta passa a ter `substituida_por` no índice (e o EPEC, `substitui`;
  índice antigo, sem os campos, lê igual) e **a retomada só a consulta, nunca a reenvia**; confirmei no `limbo.rs` da biblioteca
  que só reenvia quando recebe a NF-e assinada. Quando a SEFAZ responde, a retomada diz o que a norma manda: se **autorizou**, a
  venda já está no EPEC e a nota se **cancela** (o `cancelar` de sempre); se **não tem** a nota (217), o número se **inutiliza**,
  e só esse caso, com o 217 anotado no índice, entra numa faixa de `inutilizar` (qualquer outra pendente continua recusada). A
  nota inutilizada sai da pasta com a faixa e a NF-e assinada dela fica guardada em `nfe/inutilizacao/<ano>/`. A chave do
  `--substitui` é conferida antes de qualquer rede (da pasta, pendente, do mesmo emitente e ambiente, ainda não substituída) e o
  EPEC recusado não deixa vínculo. `pendentes` e a retomada trazem `substituida_por` e `a_fazer` (`consultar`, `cancelar` ou
  `inutilizar`). A janela continua sem oferecer o EPEC com nota sem resposta: fica para a próxima entrega.
* **Correção: a consulta que a SEFAZ recusa não tira mais a nota da pasta.** A consulta pela chave só lê a situação da nota
  (MOC 7.00, Visão Geral, 5.4), então um `cStat` de recusa nela (o consumo indevido 656, o ambiente divergente 252, a chave
  inválida 236...) é recusa do pedido, não da nota. Antes ele virava `Desfecho::Rejeitada`: a varredura do limbo dava a nota
  como final e a retomada, a consulta da pasta e a nota substituída pelo EPEC a tiravam da pasta junto com a NF-e assinada,
  liberando o número de uma nota que podia estar autorizada. Agora a consulta devolve o desfecho novo
  `Desfecho::ConsultaRecusada` (com `cStat` e motivo; `deve_consultar()` verdadeiro), `limbo::decidir` mantém o estado, a
  varredura avisa sem reenviar e a pasta fica como estava (a nota substituída mantém o vínculo, e o 217 anotado antes deixa de
  liberar a inutilização). No JSON da CLI, da API e do MCP o `status` é `consulta_recusada` (antes `rejeitada`), com saída 4,
  como a nota sem resposta. A janela diz "A SEFAZ não aceitou a consulta" e que a nota continua como estava.
* Montagem da NF-e e da NFC-e: emitente de **GO ou RJ** com CST 20, 30, 40, 41, 50, 70 ou 90 sem o valor e o motivo do
  ICMS desonerado é recusado antes de assinar, com a rejeição 934 (regra N12-90 da NT 2019.001 v1.70, que as duas UF
  aplicam pelo quadro 3.6.1). Ficam fora a devolução, a nota de ajuste e o CST 90 sem redução de base. As demais UF não
  aplicam a regra e nada muda para elas.
* `nfe::cstat`: os códigos 507, 664, 665 e 666, criados pela NT 2019.001 v1.70 (seção 5) e ausentes do MOC, entram na
  tabela com a mensagem oficial. Antes, a resposta da SEFAZ com um deles era classificada como código desconhecido.
* Interface de desktop, polimento das NF-e recebidas: a nota autorizada sem resposta mostra **"Falta responder"** (antes
  "Sem resposta sua"), e a cancelada pelo emitente ou de uso negado não mostra selo de resposta, porque não há o que responder;
  o texto de **"Nada novo"** deixa de repetir o título e diz quando a próxima busca pode ser feita; ao marcar **"Comprei, mas a venda não
  aconteceu"** o campo da justificativa recebe o foco e a janela rola até ele; o botão de produção (e o de cancelar em
  produção) passa de 4,5:1 de contraste nos temas claro e escuro; e o Tab no Início leva a vista até o botão focado.
* Interface de desktop, lista das NF-e recebidas: o nome do fornecedor deixa de ser cortado com espaço sobrando. A coluna do
  selo da nota guardava a largura de "Cancelada pelo emitente" em todas as linhas; na lista o selo diz só **"Cancelada"**
  (numa nota recebida, só o emitente cancela) e o detalhe continua dizendo por extenso. O nome ganha essa largura.

## 0.6.0 - 2026-11-27

* Interface de desktop: as **NF-e recebidas (as compras) na janela**: buscar as notas que fornecedores emitiram contra a empresa,
  ver a lista e o detalhe, baixar a nota completa, abrir o DANFE e **responder à nota** (a manifestação do destinatário).
  **Nenhuma chamada real ao Ambiente Nacional e nenhum certificado real foram usados pela interface**: tudo foi testado com um
  testes automáticos, sem rede, e o cofre em memória.
  * Notas ganha a opção **Recebidas (compras)** ao lado de NFS-e, NF-e e NFC-e (lembrada como as outras; a Nova nota continua
    oferecendo só o que se emite). A lista mostra data, fornecedor (nome e CNPJ), valor, a situação da NOTA (autorizada, cancelada
    pelo emitente, uso negado) e a resposta da EMPRESA ("sem resposta sua", ciência, confirmada, desconhecida, não realizada), com
    busca e filtro; um aviso diz quantas notas esperam resposta.
  * **Buscar notas novas** pede a distribuição ao Ambiente Nacional e diz o resultado em palavras ("3 notas novas", "nada novo", "o
    Ambiente Nacional pediu para esperar até HH:MM"). A espera e o bloqueio por consultar demais são da biblioteca: a tela mostra
    a última busca e o horário, o botão fica desligado até lá, e clicar não chama nada.
  * Detalhe: com a nota completa, o **mesmo detalhe e DANFE da NF-e emitida** (as seções foram generalizadas, não copiadas); com só
    o resumo, o que ele traz e "Baixar a nota completa", que explica que isso registra a **ciência da operação** (evento fiscal) e
    pede a confirmação. O desconhecimento não libera a nota completa, e a nota cancelada não oferece resposta.
  * **Responder à nota**: um diálogo com as quatro respostas em palavras de quem compra ("Recebi a mercadoria, está certo", "Vi a
    nota, ainda vou conferir", "Não comprei isto", "Comprei, mas a venda não aconteceu", esta com justificativa de 15 a 255). O que
    o Ambiente Nacional recusaria (ciência ou desconhecimento de nota cancelada, ciência depois da resposta final, a mesma resposta
    duas vezes) aparece ANTES de enviar, pela mesma função da biblioteca. Ambiente em destaque, marcação "Entendo que..." em
    produção (sem ela, nenhuma chamada), sem clique duplo e desfecho com o que fazer. **O prazo da resposta não é calculado pelo
    programa** (a biblioteca não o confere: quem decide é o Ambiente Nacional, que recusa com 596): a tela só repete a recusa.
  * Na aplicação: `rustnf_app::nfe::fila` (última busca e espera), `danfe_da_recebida` e, na pasta dos recebidos, onde guardar o
    DANFE. A demonstração ganhou a distribuição e a resposta do destinatário (`gzip` e `base64` só na
    demonstração e nos testes, as mesmas versões que a biblioteca já usa).
  * Demonstração: `--nfe-recebidas normal|espera|vazio` e a pasta de ensaio com três notas recebidas (só o resumo, completa com
    ciência e cancelada pelo emitente), mais três para a janela buscar.

* Interface de desktop: a **NFC-e (modelo 65) na janela, como um caixa**. **Nenhuma NFC-e real, nenhuma SEFAZ real, nenhum
  certificado real e nenhum CSC real foram usados pela interface**: tudo foi testado com uma SEFAZ de teste (transporte
  roteirizado, sem rede) e o cofre em memória.
  * Tela **Caixa** (barra lateral e seletor "NFC-e" da Nova nota): busca do produto pelo código ou nome no cadastro da NF-e,
    quantidade, cupom com o total grande, desconto, CPF opcional, pagamento (dinheiro com troco, Pix, cartão, mais de uma forma),
    produto novo com o NCM obrigatório, rascunho que sobrevive e **Enter, Enter, Ctrl+Enter** como caminho inteiro. Depois de
    autorizada, "Abrir o cupom" (PDF) e "Salvar para a impressora (ESC/POS)": o programa só gera o arquivo.
  * Desfechos: rejeitada (o número volta livre), sem resposta (só o Retomar; nunca uma segunda NFC-e para o mesmo cupom) e a
    SEFAZ fora antes de enviar, que emite em **contingência off-line** sozinha e diz o prazo para transmitir. **Fechar o caixa**
    lista o que falta transmitir e "Transmitir agora" reenvia a mesma nota, com a mesma chave.
  * Produção: a primeira venda da sessão pede "Entendo que a nota tem efeito fiscal" e a marcação vale por sessão do caixa, não
    por cupom (o caixa ficaria lento; o selo do ambiente fica à vista). Sem a marcação, nenhuma chamada.
  * Configurações, **NFC-e**: ambiente, série, `idCSC`, versão do QR Code, cupom e motivo da off-line; o **CSC** vai ao cofre e a
    tela só diz guardado ou não (com o cofre desligado ela explica e o caixa não emite com o QR Code versão 2).
  * Notas ganha o seletor **NFS-e | NF-e | NFC-e**; a lista da NFC-e reusa a da NF-e, com o detalhe, o cupom, "Conferir na
    SEFAZ", cancelar (com o aviso do prazo nacional ANTES de enviar, sem bloquear) e Retomar. Não há carta de correção nem
    inutilização da NFC-e (a aplicação não as tem). O diálogo e a lista da NF-e foram generalizados para o modelo 65, não copiados.
  * Demonstração: `--nfce-emissao autorizada|rejeitada|sem-resposta|fora` e a pasta de ensaio com NFC-e autorizada, cancelada,
    off-line dentro do prazo e sem resposta.
  * **Fica para depois:** a via do estabelecimento da off-line e a impressão direta em impressora.

* Interface de desktop: a **emissão da NF-e (modelo 55) pela janela**, num assistente de cinco passos para quem vende (para
  quem, o que vendeu, como recebeu, como entrega, conferir e enviar). **Nenhuma NF-e real, nenhuma SEFAZ real, nenhum EPEC real e
  nenhum certificado real foram usados pela interface**: tudo foi testado com uma SEFAZ de teste (transporte roteirizado, sem
  rede). A Nova nota passa a perguntar NFS-e ou NF-e (a escolha é a da tela Notas, lembrada de uma vez para outra).
  * O termo fiscal sai de uma tabela pequena (`modelo/nfe_fiscal.rs`) com a regra e a fonte de cada escolha (destino, origem,
    ICMS por regime, PIS e COFINS, frete, presença, pagamento) e um teste que confere cada CFOP na tabela da biblioteca. Onde a
    pergunta simples não decide, a tela mostra as opções; o que a pessoa digita em "Detalhes fiscais" nunca é sobrescrito.
  * Cadastro de produtos (`produtos.json`, tolerante e atômico), tela **Produtos**, "Usar como modelo" no detalhe da NF-e, "cliente
    já usado" e rascunho próprio (`rascunho_nfe.json`).
  * Conferência com os erros e avisos da montagem da aplicação em palavras e com o passo onde se corrige; em produção, sem a
    marcação "Entendo que a nota tem efeito fiscal", nenhuma chamada. Sem resposta: só o Retomar (mesma chave, nunca outra
    nota). Contingência EPEC com o motivo de 15 a 255 letras, **não oferecida enquanto há nota sem resposta na pasta**.
  * Venda para outro estado a consumidor final sem inscrição estadual: o CFOP é 6.107 (produção própria) ou 6.108 (mercadoria de
    terceiros), e no regime normal a nota leva o DIFAL (`icms_uf_dest`), que a biblioteca exige (rejeição 694). A tela pede só a
    alíquota interna do ICMS do estado do cliente e o fundo de combate à pobreza (não há tabela de alíquotas dos estados no
    programa), calcula o resto pela biblioteca e mostra "ICMS para o estado do cliente (DIFAL)" na conferência. Cliente isento
    de inscrição e ICMS já cobrado antes a quem não é contribuinte: a tela mostra os CFOP possíveis e a pessoa escolhe.
  * O cliente sem inscrição estadual de outro estado que leva a mercadoria do estabelecimento (no balcão ou com veículo dele)
    faz venda interna: CFOP 5.xxx, sem DIFAL. Só é venda para outro estado quando quem vende entrega lá. É o entendimento das
    Secretarias da Fazenda de SP (Resposta à Consulta 26844/2022) e do RS; a regra é da legislação de cada estado, e a tela
    diz o porquê no resumo.
  * Demonstração: `--nfe-emissao autorizada|rejeitada|sem-resposta|fora` e uma pasta de ensaio com três produtos.
  * Os testes da NFS-e e da lista da NF-e não mudaram de expectativa.

* Interface de desktop: a **NF-e (modelo 55)** na janela, sem a emissão (a emissão está no item acima). A tela Notas
  ganha a escolha "NFS-e | NF-e (venda de mercadoria)", lembrada de uma vez para outra na pasta de notas
  (`preferencias.json`, ignorado se ilegível). **Nenhuma NF-e real, nenhuma SEFAZ real e nenhum certificado real foram usados
  pela interface**: tudo foi conferido com testes automáticos, sem rede.
  * Configurações, seção "NF-e": ambiente próprio (homologação ou produção, separado do da NFS-e), UF, IE, regime em
    palavras, série, fantasia, endereço, contingência SVC (motivo de 15 a 255 caracteres), canhoto do DANFE e tempos. Grava
    pelo mesmo Salvar e no mesmo arquivo da NFS-e; `ca_pem` e `[nfe.urls]` seguem como estão no arquivo. O certificado é o
    da NFS-e. "Testar conexão com a SEFAZ" só pergunta o status do serviço.
  * Lista e detalhe da NF-e (busca, filtro, selos), com a nota sem resposta em destaque e o botão Retomar; abrir o DANFE
    (com a marca de cancelada), mostrar na pasta, copiar a chave e "Conferir na SEFAZ".
  * Cancelar, carta de correção (limites, quantas já foram feitas, aviso de que a nova substitui as anteriores, o que a
    carta não corrige e o texto oficial) e inutilizar números, no desenho do cancelamento da NFS-e: ambiente em destaque,
    justificativa com contador, marcação explícita em produção (sem ela, nenhuma chamada), desfecho com o que fazer.
    O cancelamento recusado com 501 diz em palavras que o prazo é o da legislação de cada estado; a interface não conta prazo.
  * O selo do ambiente da barra de título mostra o ambiente do documento que está na tela.
  * Demonstração: `--nfe-evento registrado|rejeitado|sem-resposta` e uma pasta de ensaio com NF-e autorizada, cancelada e
    sem resposta. A feature `demonstracao` passa a ligar o certificado de teste da biblioteca.
  * Os testes da NFS-e não mudaram de expectativa. Os textos da barra de título mudaram de "emissor de NFS-e nacional" para
    "emissor de notas fiscais".

* Interface de desktop: `gpui-kit` 0.10.0 -> 0.11.0 (GPUI 0.3.12 -> 0.3.14). As telas saem iguais e a janela continua
  centrada na tela principal. Uma mudança no teclado: logo ao abrir a janela, antes de qualquer clique, o Tab já leva o
  foco ao próximo controle (e o PageUp/PageDown passa a rolar a tela a partir dele); antes o Tab só andava depois que
  algum campo ou botão tivesse recebido o foco.
* Dependência `base64` 0.22 -> 0.23 (biblioteca, aplicação e linha de comando); o codificador usado continua o mesmo.

## 0.5.0 - 2026-11-26

Ao atualizar: o índice da pasta de notas ganha duas situações (`substituida` e `analise_fiscal`). **Um índice que tenha
alguma delas não é lido pela versão 0.4.0** (ela o trata como ilegível); o índice antigo, só com `autorizada` e
`cancelada`, continua sendo lido por esta versão.

* NFC-e (modelo 65) na aplicação e na linha de comando (`rustnf nfce`; `crates/rustnf-app` e `crates/rustnf-cli`; a feature
  `danfce` da biblioteca passa a ser usada por elas). **Nenhuma NFC-e real, nenhuma SEFAZ real, nenhum certificado A1 real,
  nenhum CSC real e nenhuma impressão em impressora real**; sem dependência nova. A API HTTP e o MCP da NFC-e vêm no item
  seguinte; a interface de desktop da NFC-e fica para depois.
  * Seção `[nfce]` do `rustnf.toml` (`ambiente`, `serie`, `qr_versao`, `id_csc`, `largura_danfce`, `colunas_escpos`,
    `motivo_offline`), que compartilha o emitente, o endereço, a IE, o CRT, o certificado, o cofre, as URLs de servidor de teste e a
    pasta de notas da NF-e. A seção igual ao padrão não é gravada, então um arquivo que não a usa sai idêntico.
  * O CSC (valor) vai só para o cofre, sob a chave `csc:<documento>:<ambiente>:<idCSC>` (por `rustnf nfce csc guardar`,
    `testar` e `apagar`; lido de uma linha do stdin ou de `--csc-env`, nunca de argumento). Com `qr_versao = 2` e sem CSC no
    cofre, a emissão recusa antes de numerar.
  * A NFC-e tem pasta própria, `<pasta>/nfce/`, com índice, estado e numeração só do modelo 65 (a série 1 do 65 e a série 1
    do 55 são sequências distintas). **A pasta `nfe/` e os comandos e saídas da NF-e 55 não mudam um byte**: o índice só
    ganha os campos novos (`offline`, `prazo`, `recusa`) quando a nota os tem, e o `rustnf nfe` agora recusa o pedido do
    modelo 65 dizendo que ele se emite por `rustnf nfce` (era a recusa "só o modelo 55").
  * `rustnf nfce emitir` (envio sempre síncrono, `--offline`, `--offline-se-necessario`, `--danfce`), `consultar`,
    `cancelar` (com o aviso do prazo nacional de 24 horas, MOC 7.00, Visão Geral, regra 2P12-14, que nunca bloqueia o
    envio), `status`, `pendentes` (`--retomar`, `--fechar-caixa` que sai com 4 se sobrar nota pendente) e `danfce` (`--pdf` ou
    `--escpos`, `--largura`, `--colunas`, `--resumido`, `--via-estabelecimento`; gera arquivo, nunca fala com impressora).
  * A NFC-e emitida off-line que a SEFAZ rejeita na transmissão não sai da pasta nem libera o número: fica pendente, com a
    recusa anotada e mostrada por `pendentes`. A retransmissão corrigida com a mesma chave ainda é manual.
  * **Não feito:** cancelamento por substituição (110112) e inutilização da NFC-e (a biblioteca não os tem); prazo de
    cancelamento de cada UF (sem fonte oficial no projeto).
* NFC-e na API HTTP e no MCP do `rustnf serve`, no MESMO servidor e com as mesmas regras de segurança da NF-e. **Nenhuma NFC-e
  real, nenhuma SEFAZ real, nenhum CSC real e nenhum cliente MCP de terceiros**; sem dependência nova. As rotas de NFS-e e de
  NF-e, as ferramentas delas e o `tools/list` delas não mudam (o `tools/list` só ganha as ferramentas da NFC-e).
  * Rotas: `POST /nfce/danfce` (sempre no ar: PDF de bobina ou, com `?formato=escpos`, bytes ESC/POS; `largura`, `colunas`,
    `resumido`, `via_estabelecimento`, `cancelada`), e, só com `--permitir-emissao` e o Bearer (sem a opção nem existem, 404):
    `POST /nfce/emitir` (com `offline` e `offline_se_necessario` no corpo), `GET /nfce/{chave}`, `POST /nfce/cancelar` (o aviso do
    prazo de 24 horas vai em `aviso_prazo` e nunca bloqueia), `GET /nfce/status`, `GET /nfce/pendentes` (com `pode_fechar_caixa`,
    no lugar do código de saída 4 do `--fechar-caixa`) e `POST /nfce/pendentes/retomar`. O mesmo envelope de erro e os mesmos
    códigos da NF-e: a NFC-e não autorizada volta com o JSON inteiro e o envelope `erro` (422 ou 502), para a chave da pendente
    não se perder. `GET /health` ganha `nfce` e `nfce_csc_guardado` (só booleanos); os campos antigos não mudam.
  * Ferramentas do MCP: `gerar_danfce` (leitura) e, só com `--permitir-emissao` e o Bearer, `emitir_nfce`, `consultar_nfce`,
    `cancelar_nfce`, `status_sefaz_nfce` (separada do `status_sefaz`: a NFC-e não tem SVC), `pendentes_nfce` e
    `retomar_pendentes_nfce`. O `tools/list` sem o Bearer passa de sete a oito ferramentas e, com ele, de 26 a 33.
  * **O CSC só se guarda pela linha de comando.** Nenhuma rota nem ferramenta o grava, lê ou apaga; o servidor o lê do cofre uma
    vez, ao subir. Pedido com campo de CSC é recusado antes de qualquer envio, mesmo com `?estrito=false`, e o valor não aparece em
    resposta nem na pasta de notas (testes de HTTP e de MCP).
  * `rustnf serve` sobe com a `[nfce]` do mesmo arquivo da linha de comando. Sem `[nfce]` utilizável (falta o `[nfe].uf`, ou o
    QR Code versão 2 sem CSC guardado), as rotas de efeito fiscal da NFC-e respondem 400 dizendo o que fazer; o DANFC-e, a NF-e e
    a NFS-e seguem no ar. A NFC-e tem fila própria de emissão: duas NFC-e na mesma série não gastam o mesmo número, e uma NFC-e e
    uma NF-e ao mesmo tempo numeram cada uma a sua.
  * **Não feito:** interface de desktop da NFC-e; `/nfce/conferir` e `/nfce/montar` (o pedido se confere e se monta dentro de
    `/nfce/emitir`, antes de qualquer envio); DANFC-e a partir da chave da pasta pela API (o corpo é o XML).
* Tabela de CFOP oficial embutida (módulo público `cfop`: `info`, `e_devolucao`, `vigente`, `origens`, `devolucoes_de`,
  `tabela`, `versao`; dado em `dados/cfop.json`, 619 CFOP com os indicadores da planilha publicada em 04/09/2026, IT
  2023.002 v2.00). `devolucoes_de("5405")` dá `["1411"]` e `origens("1202")` dá `["5102", "5104", "5106"]`, só pela
  descrição oficial do CFOP de devolução. A partida do módulo e das regras veio da `gaialib`, conferida contra a
  planilha e as Notas Técnicas. **Muda o que a NF-e 55 aceita:** o `montar` passa a recusar, e o `conferir` a listar, as
  rejeições 327 (devolução ou nota de crédito 03 e 06 só com CFOP de devolução; 1.949 e 2.949 só no `finNFe` 4; 5.949
  e 6.949 só com o NCM 27112100), 1179 (MEI) e 328 (CFOP de devolução fora da devolução). A retenção do ICMS do
  transporte (`transp.ret_transp.cfop`) passa a recusar com a 722 o CFOP que não é de transporte. CFOP fora da
  tabela ou da vigência e CFOP de combustível sem o grupo `comb` saem como aviso em `Montada.avisos` (770 e 660,
  que o MOC deixa à critério da UF). Três casos de contrato usavam CFOP que a regra nova recusa e foram corrigidos
  (a venda `vc30_1130_venda` tinha o 2.201, de devolução, e as notas de crédito 03 e 06 `credito_03_ref_alheia`,
  `credito_03_ref_nfce` e `credito_06_falta_ref_item` tinham o 5.949; viraram 6.102 e 2.202).
* Correção no DANFSe: a NFS-e sem incidência do ISSQN (`tribISSQN` 4) passa a trazer no bloco "Tributação Municipal
  (ISSQN)" só a frase "OPERAÇÃO NÃO SUJEITA AO ISSQN", como manda a nota 4 do item 2.4.5 da Nota Técnica 008 v1.02 (antes
  o bloco saía inteiro). Imunidade e exportação continuam com o bloco inteiro.
* DANFC-e (feature nova `danfce` = `nfe` + `danfse`, sem dependência nova): `danfce::dados` (conteúdo por divisão I a IX do
  Manual de Padrões do DANFE NFC-e e QR Code 6.0, em JSON estável), `danfce::pdf` (bobina de 80 mm ou 58 mm, altura pelo
  conteúdo, QR Code de nível M com zona quieta de 10%, escritor e fonte do DANFSe) e `danfce::escpos` (bytes para
  impressora térmica: 48, 42 ou 32 colunas, PC850, PC860 ou Windows-1252, QR Code pelo comando nativo, corte opcional; sem abrir
  impressora). Só sai cupom de nota autorizada, cancelada ou emitida em contingência off-line ainda pendente (com
  "EMITIDA EM CONTINGÊNCIA / Pendente de autorização" abaixo do cabeçalho e da identificação, "Via consumidor" e a
  segunda via "Via do Estabelecimento"); nota sem protocolo fora da contingência, denegada, rejeitada e NF-e 55 são
  recusadas com o motivo. O documento do consumidor sai como está no XML (o Manual não permite máscara); nome e endereço são
  opcionais (`consumidor_com_nome_e_endereco`) e saem sempre na entrega a domicílio. **Nenhuma impressão em impressora
  real, nenhum DANFC-e conferido por fiscal ou SEFAZ e nenhum QR Code lido por aplicativo de consulta de SEFAZ.**
  * `nfe::ler` passa a ler o modelo 65 (`nfeProc`, `procNFe` e `NFe` solta, com o `infNFeSupl`); a NFC-e só existe no leiaute
    4.00 (o 3.10 é recusado com `ErroLeitura::NfceLeiaute`) e outros modelos continuam recusados. A NF-e 55 sai idêntica.
    O caso de erro "modelo 65" de `nfe_leitura.json` virou o do modelo 57. `nfe::conferir` e os pedidos da SEFAZ não mudam.
  * Os formatos de impressão do DANFE (valor, quantidade, documento, data no fuso da UF) passaram para `nfe::impressao`, sem
    mudar um byte do DANFE.
* NFC-e (modelo 65) na biblioteca (features `nfe` e `nfe_sefaz`): montagem, QR Code, envio e contingência off-line. A
  partida da leitura e da montagem da NF-e e do cálculo do QR Code veio da `gaialib`; o resto, das fontes oficiais de
  `docs/FONTES.md`. **Nenhum envio a uma SEFAZ real, nenhum certificado A1 real, nenhum CSC real e nenhum QR Code lido por
  um aplicativo de consulta de SEFAZ**; sem dependência nova.
  * `montagem::montar` e `conferir` montam o modelo 65 com as regras do MOC 7.00 e da NT 2026.002 v1.11 e o código da
    rejeição (38 casos); as mesmas regras valem para a NF-e com `tpImp` 6. O destinatário é opcional na NFC-e. A NF-e com
    `tpImp` 4 ou 5 (710) e com `tpEmis` 9 sem `tpImp` 6 (711) passa a ser recusada (antes não havia a regra).
  * `montagem::assinar` e a nova `assinar_com` (`OpcoesQr`, `Csc`): a NFC-e e a NF-e com `tpImp` 6 saem com o `infNFeSupl` entre o
    `infNFe` e a `Signature`; QR Code versão 3 (sem CSC, o padrão) e versão 2 (com CSC), on-line e off-line, com a tabela
    de endereços por UF e ambiente (`dados/nfce_qrcode.json`, com a fonte de cada linha; AM, MA e a homologação de RR
    ficam de fora e recusam com o motivo). O `assinar` deixa de recusar a nota com `tpImp` 6. O CSC não vai no pedido
    JSON (`docs/NFE_PEDIDO.md`).
  * `sefaz::tabela::url_nfce` e `dados/nfce_ws.json`: os endereços da NFC-e (8 autorizadores, 27 UF); `ClienteSefaz`
    autoriza (sempre em lote síncrono), consulta e cancela (110111) pela chave do modelo 65, e `status_nfce`;
    `autorizar_assincrono` recusa a NFC-e. `sefaz::contingencia::passo_offline` e `montagem::prazo_de_transmissao` dizem o
    que fazer com a NFC-e emitida em contingência off-line e até quando. `pedidos::chave_valida_nfce`, `cons_sit_nfce` e
    `evento::cancelamento_nfce` são novos; os pedidos que eram da NF-e continuam recusando a chave do modelo 65.
  * **Fica para depois:** as faces (aplicação, linha de comando, API HTTP e MCP), o cancelamento por
    substituição (110112) e a inutilização da NFC-e.
* NF-e (modelo 55), distribuição de DF-e e manifestação do destinatário, na biblioteca (feature `nfe_sefaz`; as faces estão no item seguinte). **Nenhuma chamada ao Ambiente Nacional real e nenhum certificado A1
  real**; sem dependência nova.
  * `rustnf::nfe::sefaz::dfe`: o pedido `distDFeInt` 1.01 (`distNSU`, `consNSU`, `consChNFe`; CNPJ, inclusive o
    alfanumérico, ou CPF), o cliente `ClienteSefaz::distribuir`, `distribuir_nsu`, `distribuir_chave` e `sincronizar`
    (endereço do Ambiente Nacional pela tabela oficial; `Servico::DistribuicaoDfe` é novo) e o `Cursor` que a aplicação
    persiste (`para_json` e `de_json`). O cursor só anda para o `ultNSU` devolvido, nunca pula nem repete um NSU nem
    volta; o NSU que falta no meio do lote vira lacuna e `sincronizar` o busca por `consNSU` (faixa maior que 500 NSU
    não se persegue: o Ambiente Nacional só guarda 90 dias); depois do 137 e do `ultNSU` igual ao `maxNSU` a
    distribuição espera uma hora (a consulta de um NSU ou de uma chave segue livre), e o 656 bloqueia toda consulta por
    uma hora, também na consulta por chave. Cada `docZip` vem aberto, com limite de 20 MB na descompressão, e lido
    (`resNFe`, `resEvento`, `procNFe`, `procEventoNFe`); esquema desconhecido, XML que não lê e `docZip` que não abre
    voltam no mesmo `Doc`, com o texto cru e o motivo, nunca descartados.
  * `ClienteSefaz::manifestar` e `evento::manifestacao`: os eventos 210200, 210210, 210220 e 210240 no Ambiente Nacional
    (`cOrgao` 91, autor o destinatário, `nSeqEvento` 1), com a justificativa por tipo (obrigatória na operação não
    realizada, opcional no desconhecimento, proibida nos outros dois), a conferência das combinações que o MOC recusa (650,
    651, 655 e 573) e do CNPJ-base ou CPF do certificado; o prazo (596) não é conferido. A resposta perdida se resolve como nos outros eventos: a
    consulta da NF-e antes de qualquer reenvio.
  * **Muda o que se aceita:** `155` ("cancelamento homologado fora de prazo") só vale como registro no cancelamento; num
    evento de outro tipo passa a ser rejeição. `pedidos::envelope` embrulha o `nfeDadosMsg` na operação
    `nfeDistDFeInteresse` quando o serviço é a distribuição (os outros serviços não mudam).
* NF-e: documentos RECEBIDOS e manifestação do destinatário na aplicação (`rustnf-app`), na linha de comando (`rustnf nfe
  recebidas sincronizar|listar|baixar|manifestar|cursor`), na API HTTP (`/nfe/recebidas/...`) e no MCP (`sincronizar_recebidas`,
  `listar_recebidas`, `baixar_recebida` e `manifestar_recebida`). **Nenhuma chamada ao Ambiente Nacional real e nenhum
  certificado A1 real**; sem dependência nova nas crates publicadas (`flate2` e `base64`, que a biblioteca já usa, entram só
  como dependência de teste de `rustnf-app` e `rustnf-cli`).
  * Pasta `nfe/recebidas/` dentro da `[notas].pasta`, separada das notas emitidas: `<AAAA>/<MM>/<chave>-resNFe.xml`,
    `-procNFe.xml`, `-<tipo>-<seq>-procEventoNFe.xml` e `-resEvento.xml`, `outros/` (o que não tem chave de NF-e ou não abriu),
    `indice.json` (chave, emitente, valor, data e situação: `resumo`, `completa`, `ciencia`, `confirmada`, `desconhecida`,
    `nao_realizada`, `cancelada`, `denegada`) e `cursor-<ambiente>-<documento>.json`, um por ambiente e interessado. A pasta e
    a configuração da 0.4.0 continuam lidas; `nfe notas reindexar` não enxerga os recebidos.
  * O cursor só anda DEPOIS de os documentos do lote e o índice estarem gravados: queda no meio de um lote refaz o mesmo lote
    e nunca pula NSU. O documento que não abriu é guardado e relido por `consNSU` na sincronização seguinte. O 137 e o 656
    ficam gravados no cursor: antes da hora a chamada responde quando tentar, sem ir à rede, e sai com 0 (esperar não é
    falha); o 656 sai com 3.
  * Manifestação (210200, 210210, 210220, 210240) com o que a pasta sabe conferindo o pedido antes da rede (ciência depois de
    conclusiva, repetição, cancelada ou denegada); o evento registrado vai para a pasta ao lado da nota. `baixar --ciencia`
    registra a ciência antes de consultar a chave, porque o Ambiente Nacional só entrega a NF-e completa a quem manifestou
    (NT 2014.002 v1.02d, item 3, texto do serviço e nota 1 da tabela de documentos; o desconhecimento não a libera).
  * `[nfe.urls]` aceita `distribuicao` (endereço do servidor de teste). Na API e no MCP, tudo o que fala com o Ambiente Nacional exige
    `--permitir-emissao` e o Bearer; `listar_recebidas` não usa a rede, mas lê os documentos da empresa e exige o mesmo.
    `tools/list` autenticado passa de 22 para 26 ferramentas; sem o Bearer continua com 7.
* NF-e: o código do crédito presumido (`cCredPres`) passa a ser conferido pela tabela oficial (IT 2025.002 v1.70, 13
  códigos), não só pelo formato de 2 dígitos, no grupo `gCredPresOper` do item (`reforma::calculo`) e no evento
  211110. Cada regra da NT 2025.002 v1.53 aparece com a sua rejeição: código inexistente (1055; `UB122-10`,
  `2P25a-10`); grupo do IBS informado onde o código não o permite (1053; `UB123-10`, `2P26-10`) ou ausente onde o
  exige (1054; `UB123-20`, `2P26-20`); o mesmo para a CBS (1050 e 1058; `UB127-10`, `UB127-20`, `2P30-10`, `2P30-20`).
  Indicador vazio na planilha conta como "não permite". Novo módulo público `reforma::credpres` (`registro`,
  `descricao`, `tabela`, `versao`, `conferir_grupos`), com o dado em `dados/ccredpres.json`. **Muda o que se aceita:**
  um pedido que a SEFAZ recusaria agora é recusado antes do envio; no teste do evento 211110, o código `01` com só o
  grupo do IBS passou para `08` (o `01` exige IBS e CBS: seria a rejeição 1058). As colunas "apropria via nota", "via
  evento", `indNFe` e a vigência estão na consulta, mas nenhuma regra da NT as transforma em rejeição, então a
  montagem não as aplica. Nenhuma SEFAZ real foi chamada.
* Apresentação: o README, a descrição dos crates `rustnf` e `rustnf-cli` e o repositório passam a dizer que o rustnf
  emite NFS-e e NF-e (modelo 55), com um quadro do que cada uma tem hoje; a interface de desktop segue só com a NFS-e.
* NF-e: a produção do pacote de esquemas PL_010h (NT 2026.005 v1.00, Simples Nacional, e NT 2026.008, valor líquido do
  produto) passa de 16/11 para **14/12/2026**, pelo aviso do Portal Nacional da NF-e de 13/11/2026. Até 13/12, em produção,
  a montagem recusa os campos do PL_010h (`tpRegimeIBSCBS`, `gTribSN`...) com a rejeição 225 que a SEFAZ daria; em
  homologação nada muda (desde 26/10/2026). A NT 2025.002 v1.53 não foi adiada e segue em 16/11.
* NF-e (modelo 55), faces, parte 2: API HTTP (`/nfe/`) e MCP no mesmo `rustnf serve`, sobre as mesmas funções de
  `rustnf_app::nfe` que a linha de comando usa. **Nenhuma NF-e real foi emitida, nenhum certificado A1 real foi usado e
  nenhuma SEFAZ real foi chamada**; uma dependência nova no `rustnf-cli` (`async-trait`, já usada pela biblioteca).
  * Rotas: `POST /nfe/conferir`, `/nfe/montar` (nunca assina) e `/nfe/danfe` (sempre no ar, sem rede); e, só com
    `--permitir-emissao` e o Bearer (sem a opção, 404): `POST /nfe/emitir`, `/nfe/epec`, `/nfe/cancelar`,
    `/nfe/corrigir`, `/nfe/inutilizar`, `/nfe/pendentes/retomar`, `GET /nfe/{chave}`, `/nfe/status` e `/nfe/pendentes`.
    `GET /health` ganha `"nfe"` (a NF-e pode falar com a SEFAZ); os campos que já existiam não mudam. O que a SEFAZ não
    autoriza volta com o JSON completo e o envelope `erro` (422 recusa, 502 sem resposta); campo desconhecido recusa o
    pedido antes de qualquer envio.
  * Ferramentas MCP: `conferir_nfe`, `montar_nfe`, `gerar_danfe` (leitura) e `emitir_nfe`, `consultar_nfe`,
    `cancelar_nfe`, `corrigir_nfe`, `inutilizar_nfe`, `status_sefaz`, `registrar_epec` e `retomar_pendentes_nfe` (só com
    emissão e o Bearer). `tools/list` sem o Bearer passa de 4 para 7 ferramentas e, com ele, de 11 para 22; nada da NFS-e
    mudou.
  * O servidor numera, reserva faixa e retoma uma operação por vez: duas emissões simultâneas na mesma série não gastam o
    mesmo número. Sem `[nfe].uf`, as ações de efeito fiscal da NF-e respondem em palavras o que configurar.
  * `rustnf_app::nfe` ganha `conferencia_json` e `erro_da_retomada`, que a linha de comando também passa a usar (mesma saída).
* NF-e (modelo 55), faces, parte 1: a camada de aplicação (`rustnf-app`) e a linha de comando `rustnf nfe` (a API HTTP e o
  MCP vieram na parte 2, e a interface de desktop vem depois). Nenhuma crate nova. **Nenhuma NF-e real foi emitida, nenhum
  certificado A1 real foi usado e nenhuma SEFAZ real foi chamada.**
  * Configuração: seção `[nfe]` (`ambiente`, `uf`, `ie`, `crt`, `regime_pis_cofins`, `serie`, `contingencia` e
    `motivo_contingencia`, `fantasia`, `tempo_limite_s`, `tentativas_retorno`, `intervalo_retorno_s`, `canhoto`, `ca_pem`),
    `[nfe.endereco]` e `[nfe.urls]` (endereços de um servidor de teste local), e as variáveis `RUSTNF_NFE_AMBIENTE`,
    `RUSTNF_NFE_SERIE`, `RUSTNF_NFE_CONTINGENCIA` e `RUSTNF_NFE_TEMPO_LIMITE`. O CNPJ ou CPF, o nome e o município do
    `[emitente]`, o certificado e o cofre do `[sefin]`, a folga do relógio e a pasta de `[notas]` valem também para a NF-e.
    O ambiente da NF-e (`homologacao` por padrão) é independente do `[sefin].ambiente` da NFS-e. O arquivo da versão 0.4.0
    continua sendo lido sem mudança.
  * Pasta de notas da NF-e em `<pasta>/nfe/`, separada da NFS-e: `nfeProc`, NF-e assinada pendente, eventos, faixas
    inutilizadas, `indice.json` e `estado.json` por série, com a mesma gravação atômica e a mesma trava. A NF-e assinada é
    gravada como `pendente` **antes** de ir à rede. Numeração: autorizada e denegada gastam o número, rejeitada não,
    número pulado se inutiliza (MOC 7.00, Anexo I, regras 2B08-10, 2B08-20, 2B08-40 e 3B08-100, e Visão Geral, 5.3).
    Situações: `autorizada`, `denegada`, `cancelada`, `pendente`, `inutilizada` e `epec`. A pasta e a numeração da NFS-e
    não mudam.
  * Aplicação (`rustnf_app::nfe`), uma função por ação: emitir (completa o pedido com a configuração, confere, monta,
    assina, grava pendente, envia e grava o resultado), consultar, cancelar, corrigir (a sequência da carta sai da pasta),
    inutilizar, status, EPEC, retomar os pendentes (a varredura do limbo da biblioteca sobre a pasta: consulta a mesma
    chave e reenvia a mesma NF-e, sem nota gêmea) e DANFE. As mensagens dizem em palavras o que houve e o que fazer, com
    o `cStat`.
  * Linha de comando: `rustnf nfe montar`, `conferir`, `emitir`, `consultar`, `cancelar`, `corrigir`, `inutilizar`,
    `status`, `epec`, `pendentes [--retomar]`, `danfe` e `notas listar|exportar|reindexar|numero`, com as mesmas opções
    globais, `--json` e códigos de saída (0 ok, 2 uso, 3 recusa de regra, 4 sem resposta ou serviço parado). `completar`
    cobre os comandos novos.
  * **Fica de fora:** interface de desktop, NFC-e, manifestação do destinatário e
    documentos recebidos.
* NF-e (modelo 55), DANFE em PDF (feature `danfe` = `nfe` + `danfse`, nenhuma crate nova): `rustnf::danfe::{dados, pdf}`
  desenham o DANFE A4 retrato direto no PDF, com o escritor do DANFSe (que segue com os mesmos bytes), em Liberation
  Serif (a métrica da Times New Roman que o item 3.7 do Anexo II manda usar; mesma licença SIL OFL 1.1). Blocos e
  medidas do item 3.8.1 do Anexo II do MOC 7.00, corpos de fonte mínimos do 3.7 (os campos crescem na altura em vez de o
  texto descer abaixo do corpo), itens em várias folhas com o cabeçalho de identificação repetido e "FOLHA nn/total"
  (3.5 e 3.10.2), continuação das informações complementares, canhoto e logotipo opcionais. O código de barras é o
  CODE-128 da chave (conjunto C; B só onde a chave tem letra), com margem clara de 10 módulos e módulo de pelo menos
  0,2 mm; `danfe::barras::decodificar` lê as barras de volta. Situações: homologação, cancelada, denegada, nota sem
  protocolo (só prévia, com marca), contingência com formulário de segurança (campos 1 e 2 do item 3.9.2, com o
  código de barras dos dados da NF-e), SVC e EPEC (protocolo do evento nas `Opcoes`, como sai de
  `nfe::sefaz::protocolo_epec_danfe`), com as expressões e o motivo e a hora de entrada em contingência que o Anexo III
  e a Visão Geral mandam imprimir. O leiaute da Reforma Tributária (NT 2026.010 v1.00: bloco IBS/CBS/IS, CRT, QR Code
  e as bases, alíquotas e valores por item) vale para a emissão a partir de 01/12/2026 (`nfe::vigencias`); antes disso
  vale o do MOC, e `Leiaute::Rtc` o força. Contrato em `tests/casos/danfe.json`. **Fica de fora:** NFC-e (DANFE NFC-e),
  as faces (aplicação, linha de comando, API, MCP e interface), o DANFE em paisagem e as colunas de ICMS ST por item.
  O ponto de partida foi o desenho equivalente da `gaialib`. **Nenhum DANFE foi conferido por fiscal ou SEFAZ e nenhum
  foi impresso em papel.**
* NF-e (modelo 55), ICMS monofásico sobre combustíveis (NT 2023.001 v1.60): os grupos `ICMS02`, `ICMS15`, `ICMS53` e
  `ICMS61` (CST 02, 15, 53 e 61, também no CRT 1) no pedido (13 campos novos em `itens[].icms`), na montagem e nos totais
  do `ICMSTot` (`qBCMono`, `vICMSMono`, `qBCMonoReten`, `vICMSMonoReten`, `qBCMonoRet`, `vICMSMonoRet`, só com valor). Regras
  conferidas antes do envio: 959 (sem o grupo `comb`), 508 (não contribuinte), 767, 768 e 769 (quantidade obrigatória), 962 e
  964 (valor = quantidade x alíquota ad rem, com o fator 0,3333 do biodiesel e do diesel B; só na nota normal) e a soma do
  `vICMSMonoReten` no `vNF` e no `vItem` (W16-10 e VB01-10). Os campos fora do XSD e os de outro CST são recusados. As regras
  revogadas (961, 963, 965 e 966) e a conferência do `cProdANP` com a Tabela de Combustíveis Monofásicos (960, e 959 pela
  tabela) não entram. O ponto de partida foi a correção equivalente da `gaialib`. O percentual de redução da alíquota ad rem
  zero é aceito, como no XSD. **Nenhuma chamada a uma SEFAZ real foi feita.**
* NF-e (modelo 55), cliente dos webservices da SEFAZ, parte 2: eventos, inutilização e contingência SVC, na mesma
  feature `nfe_sefaz` (nenhuma crate nova). **O DANFE, as faces (aplicação, linha de comando, API, MCP, interface), a
  distribuição de DF-e e a manifestação do destinatário não estão nesta parte. Nenhuma chamada a uma SEFAZ real foi
  feita.**
  * `nfe::sefaz::evento` (puro): `cancelamento` (110111, `nProt` de 15 ou 17 dígitos, justificativa de 15 a 255),
    `carta_correcao` (110110, sequência de 1 a 20, texto fixo de `xCondUso` do esquema; a carta nova substitui as
    anteriores), `epec` (110140, dados tirados da NF-e com `tpEmis` 4, `cOrgao` 91 do Ambiente Nacional) e `evento_rtc`
    (os 13 eventos de apuração do IBS/CBS da NT 2025.002 v1.53 mais o 110001; o 211120, eliminado pela NT, e os do
    Fisco ficam de fora). `Montado::assinar` assina o `infEvento` com o A1 e monta o `envEvento`.
  * `nfe::sefaz::inutilizacao`: o `inutNFe` com as regras da tabela 5-12 (faixa de até 10.000 números, ano de 2006 até o
    atual) e `disponivel`/`eliminada_em`: AC, BA e SP perderam o serviço em 11/11/2026 nos dois ambientes (NT 2023.002
    v1.02) e o cliente devolve o erro em palavras sem chamar a rede. O `inutNFe` é só de CNPJ, como o esquema nacional.
  * `nfe::sefaz::svc`: a SVC de cada UF pelo Ato COTEPE/ICMS 39/12 (SVC-AN: `tpEmis` 6; SVC-RS: `tpEmis` 7) e o que a
    SVC atende, pelo manual de contingência (MOC 7.00, Anexo III, 2.1.3.4). A nota com `tpEmis` 6 ou 7 vai ao endereço
    da SVC, e a consulta, o recibo e o cancelamento dela também; a carta de correção de uma nota da SVC vai à SEFAZ de
    origem (a SVC não a registra) e a inutilização nunca vai à SVC. O `tpEmis` que não é o da SVC da UF é recusado antes
    da rede (rejeição 713). `status_svc` consulta o status da SVC (107, 113 e 114). A montagem passa a exigir `dhCont`
    e `xJust` nos `tpEmis` 6 e 7 (Anexo III, 2.1.3.5; o Anexo I não tem rejeição para isso). A página de homologação do
    Portal lista o PI na SVC-RS e o `NfeInutilizacao` na SVC-AN; o Ato e o manual dizem o contrário.
  * `ClienteSefaz`: `cancelar`, `corrigir`, `registrar_epec`, `registrar_evento_rtc` e `inutilizar`, com o resultado
    tipado em palavras (`DesfechoEvento`: registrado, registrado fora do prazo, sem vínculo, prazo vencido, EPEC
    bloqueado, rejeitado, indisponível, não registrado, sem resposta; `DesfechoInutilizacao`). Evento sem resposta
    consulta a nota (que devolve os eventos) antes de qualquer reenvio: achou, devolve o registro; a consulta respondeu
    sem o evento, reenviar o MESMO evento é seguro; sem resposta nem da consulta, manda consultar de novo. A duplicidade
    573 também se resolve pela consulta. `resposta_evento` lê o `retEnvEvento` e o `retInutNFe` e monta o
    `procEventoNFe` e o `ProcInutNFe` pelo texto cru.
  * A resposta com o XML escapado dentro do `nfeResultMsg` (texto em vez de elemento) passa a ser lida, em todos os
    serviços.
  * Correção: a frase da consulta que acha só o EPEC (124) saía com uma fileira de espaços no meio.
  * Os pedidos, a carta de correção, o EPEC, os 14 eventos de apuração, o `inutNFe` e os documentos de distribuição foram
    validados nos esquemas XSD oficiais fora do repositório. Os eventos, a inutilização e a SVC partiram da `gaialib`;
    aqui foram reescritos e cobertos por casos novos.
* NF-e (modelo 55), cliente dos webservices da SEFAZ, parte 1, atrás da nova feature `nfe_sefaz` (= `nfe` + as
  dependências que a `sefin` já usa; nenhuma crate nova). **Nenhuma chamada a uma SEFAZ real foi feita.**
  * `nfe::sefaz::tabela`: endereços dos webservices lidos das páginas oficiais "Relação de Serviços Web" (produção e
    homologação; 15 tabelas, 96 endereços por ambiente), UF -> autorizador e a lista da contingência.
  * `nfe::sefaz::pedidos` e `resposta`: `consStatServ`, `enviNFe` (síncrono e assíncrono), `consReciNFe` e `consSitNFe`;
    envelope SOAP 1.2 sem `nfeCabecMsg`; leitura de `retConsStatServ`, `retEnviNFe`, `retConsReciNFe` e `retConsSitNFe`. A
    NF-e vai no lote como veio assinada, sem reescrever um byte, e o `nfeProc` usa o `protNFe` recortado do texto da
    resposta.
  * `nfe::sefaz::ClienteSefaz`: `status`, `autorizar` (síncrono), `autorizar_assincrono` (só até a data de corte da NT
    2023.002 v1.02 de cada ambiente), `retorno` (consulta do recibo com espera e tentativas configuráveis) e `consultar`.
    Resposta perdida vira consulta pela chave antes de qualquer reenvio; duplicidade 204 devolve a nota já autorizada;
    539 diz qual é a nota que tem o número. O resultado diz em palavras se a nota foi autorizada, denegada, rejeitada ou
    ficou sem resposta, e o que fazer.
  * `nfe::sefaz::limbo`: a varredura das notas enviadas sem resultado (espera crescente, aviso, reenvio da mesma NF-e).
  * Transporte real: `reqwest` com mTLS pelo certificado A1, raízes vigentes da AC Raiz da ICP-Brasil somadas às do
    `webpki-roots` só neste cliente (`dados/icp_brasil_raizes.crt`), tempo limite configurável, resposta limitada a 16
    MB e raiz extra para servidor de teste local. O que o `nfse::sefin` já fazia para montar o cliente TLS agora mora num módulo
    comum (`https`), sem mudar o comportamento dele.
  * A recuperação da nota e a varredura do limbo partiram da `gaialib`; aqui foram reescritas e cobertas por casos novos.
* NF-e (modelo 55), base da biblioteca, atrás da feature `nfe` (sem dependência nova). **A NF-e ainda não emite (o envio vem no item do cliente da SEFAZ, acima)**: só
  chave, leitura e tabelas.
  * `chave_dfe`: a chave de acesso de 44 posições (NF-e e NFC-e). `montar` recusa campo que não cabe, UF ou modelo
    desconhecido, CPF ou CNPJ do emitente com dígito verificador inválido e `cNF` que a regra B09-30 recusa; `validar`,
    `decompor`, `formatar`, `limpar` e `achar` (texto de OCR e URL de QR Code) completam. O emitente CPF da chave é o da
    série 910 a 969 e o da Nota Fiscal Fácil (`tpEmis` 3, 5º dígito do número igual a 2); na série 890 a 899 a chave leva
    o CNPJ da SEFAZ e `nfe::conferir` não a compara com o emitente do XML (NT 2021.002 v1.12, itens 2.1 e 2.2). O que a
    NFS-e usa não mudou.
  * `nfe::ler`: lê o `nfeProc` ou a `NFe` solta (leiautes 3.10 e 4.00) para a struct `Nfe`, com decimal exato e data com
    fuso; recusa DTD, XML de outro documento, modelo diferente de 55 e campo fora do formato, com erro tipado.
    **A leitura não confere a assinatura XML nem o `digVal`.** `nfe::conferir` aponta divergência entre a chave e o `ide`,
    entre os totais e a soma dos itens e entre as duplicatas e a fatura.
  * `nfe::cstat`: tabela dos 953 códigos de retorno (MOC 7.00 Anexo I e Visão Geral, e Notas Técnicas), com a mensagem oficial e a
    classe (autorizada, cancelada, denegada, rejeitada, processamento). O `cStat` 110 (Uso Denegado) é classe denegada.
  * `nfe::vigencias`: calendário das Notas Técnicas por ambiente, com as datas conferidas no cronograma de cada NT.
  * A chave de acesso e a leitura da NF-e partiram da `gaialib`; aqui foram reescritas e cobertas por casos novos, com
    documentos fictícios.
* NF-e (modelo 55), montagem e assinatura, atrás da feature `nfe` (sem dependência nova). **O envio vem no item do cliente da SEFAZ, acima**:
  não há cliente da SEFAZ, DANFE, linha de comando, API nem interface para ela.
  * `nfe::montagem`: o pedido em JSON (`nota_de_json`, formato em `docs/NFE_PEDIDO.md`) vira a `Nota` e o XML `NFe` 4.00
    do modelo 55 (`montar`), na ordem do XSD PL_010h: ide (referenciadas, intermediador, contingência, `cIndOp`), emit,
    dest, retirada e entrega, det/prod (veículo novo, CEST, benefício fiscal), ICMS completo (CST e CSOSN, ST, diferimento,
    desoneração, partilha, repasse, FCP, ICMS efetivo), IPI, PIS, COFINS, ICMSUFDest (DIFAL), IBS/CBS, compra
    governamental, pagamento antecipado, valor líquido do produto, totais (`ICMSTot`, `IBSCBSTot`, `vNFTot`), transporte
    (`modFrete`), pagamento e cartão, informações adicionais e responsável técnico. A mesma entrada dá o mesmo XML: o
    `cNF` e a data de emissão vêm do pedido.
  * `conferir` devolve as rejeições do MOC e das Notas Técnicas (`<cStat>-Rejeicao: ...`) que a nota levaria, antes de
    gastar o número; `montar` recusa, com o campo e o código da rejeição, o que o leiaute não aceita.
  * `assinar` assina o `infNFe` com o A1 pelo módulo `assinatura`: RSA-SHA1 e digest SHA-1, os únicos que o
    `xmldsig-core-schema_v1.01.xsd` da NF-e aceita (a NFS-e usa SHA-256). O DANFE simplificado (`tpImp` 6) monta mas não
    assina: pede o QR Code, que ainda não existe. O modelo 65 (NFC-e) é recusado.
  * Campo desconhecido no pedido: aviso (`campos_desconhecidos`) e, no modo estrito (`nota_de_json_estrito`), recusa.
  * `reforma::calculo` (feature `nfe`): o IBS/CBS de mercadoria por item e o total (`ibscbs_do_item`, `totalizar`,
    `vnftot`); mais `grupo_exigido`, `tributos_somam_no_total`, `mono_modalidade` e `indop::erro_nfe`.
  * Simples Nacional (NT 2026.005, tabela da seção 2.3): o Simples sem regime regular do IBS/CBS (CRT 1, sem
    `tpRegimeIBSCBS`) leva o item SEM o `gIBSCBS`, mesmo quando o CST o exige, e COM o `gTribSN` (`gIBSSN` e
    `gCBSSN`); a montagem exige o `gTribSN` nesse regime. No CRT 2 sem regime regular o `gCBS` vai com a alíquota
    zerada.
  * A montagem, o cálculo e as regras partiram da `gaialib`; aqui foram reescritos e cobertos por casos novos, com
    documentos fictícios e o XML validado no XSD oficial.
* NF-e (modelo 55), grupos da montagem (feature `nfe`, sem dependência nova). **A NF-e ainda não é enviada.**
  * Item: `comb` (combustível, com CIDE, encerrante, origem 0 a 30 e GLP), `med` (medicamento) e `rastro` (lotes, até 500);
    um grupo específico só por item (`veicProd`, `med` ou `comb`). Nota: `cobr` (fatura e duplicatas), `transp` completo
    (transportadora, `retTransp`, veículo, reboques, vagão, balsa, volumes e lacres), `exporta` e `compra`, na ordem do XSD.
    Rejeições conferidas: 461, 855, 856, 817, 379, 380, 909 e 858 (combustível), 873, 877 e 870 (medicamento e lote),
    905, 901, 902, 852, 900, 850 e 851 (cobrança), 542, 543, 559 e 868 (transporte), 355 e 356 (exportação).
  * **DIFAL**: as regras 694 e 695 passam a ler a UF do local de entrega e o `cProdANP` do combustível, que a montagem nunca
    repassava a elas. Antes, a entrega na UF do emitente continuava exigindo o `ICMSUFDest`, a entrega em outra UF continuava
    recusando o grupo e o combustível derivado de petróleo fora da lista da ANP não dispensava nem proibia o grupo.
    Nenhum XML de caso anterior mudou.
  * **Canal de avisos**: `Montada` ganha `avisos` e há `montagem::avisos(&Nota)`; aviso nunca impede a montagem nem muda o
    XML. Campo novo e opcional do pedido, `regime_pis_cofins` (`cumulativo` ou `nao_cumulativo`, não vai ao XML), para o
    aviso de CST e alíquota de PIS/COFINS que não combinam com o regime (Leis 10.637/2002, 10.833/2003, 9.715/1998 e
    9.718/1998). Segundo aviso: Simples sem regime regular com CST que exige o `gIBSCBS` (tabela 2.3 da NT 2026.005 contra a
    regra UB13-30 da NT 2025.002, rejeição 1022).
  * Quem monta `Nota`, `Item` ou `Montada` por literal de struct precisa dos campos novos (`transp`, `cobr`, `exporta`,
    `compra`, `regime_pis_cofins`; `combustivel`, `med`, `rastro`; `avisos`). `montar` não mudou de assinatura.
* Reforma: o aviso ao optante do Simples Nacional passa a explicar a opção pelo regime regular do IBS e da CBS (LC 123/2006,
  art. 13, §§ 9º a 11, incluídos pela LC 214/2025, art. 517, na redação da LC 227/2026, com efeito a partir de 1º/1/2027):
  vale por semestre iniciado em janeiro ou julho, é irretratável no semestre e é feita em setembro ou março, antes dele.
* Consulta da DPS: `rustnf consultar --dps <id>` (ou `--serie` e `--numero`, com o `[emitente]` da configuração),
  `GET /dps/{id}` e a ferramenta MCP `consultar_dps` devolvem a chave da NFS-e que a DPS gerou, e a nota com
  `--com-nota`. O Id fora da forma é recusado antes da rede.
* Consulta de evento: `rustnf evento consultar`, `GET /nfse/{chave}/eventos/{tipo}/{sequencia}` e `consultar_evento`.
  O evento devolvido é conferido contra a chave e o tipo pedidos: a resposta de outra nota ou de outro tipo, ou um
  corpo que não é um evento, é erro, não sucesso. Isso vale também para a conferência do cancelamento.
* Eventos além do cancelamento: `rustnf evento registrar`, `POST /eventos` e `registrar_evento` registram os eventos
  que o contribuinte pede (por exemplo o 101103, pedido de análise fiscal); o 101103 registrado marca a nota da pasta
  como em análise fiscal. O cancelamento (101101) e os eventos do fisco e do sistema são recusados antes de qualquer
  envio, dizendo o que fazer ou quem os registra. `rustnf evento tipos` lista os tipos do contribuinte.
* Atualização das situações em lote: `rustnf notas atualizar`, `POST /notas/atualizar` e `atualizar_situacoes`
  conferem na Sefin as notas da pasta (cancelada, substituída, em análise fiscal), uma nota e uma consulta por vez,
  com intervalo entre as consultas (200 ms por padrão). Nota que a pasta dá como cancelada ou substituída e que a
  Sefin não mostra assim nunca volta para autorizada: vai para as falhas, como divergência.
* A situação da nota na pasta passa a ter `substituida` (105102) e `analise_fiscal` (101103 sem decisão do fisco);
  aparecem no selo, no filtro e no detalhe da lista de notas da interface, que não ganhou tela nova. O `reindexar`
  aproveita todas as situações do índice anterior, não só a cancelada.
* Interface de desktop, **eventos na tela**: "Conferir situação na Sefin" nas Notas (as notas que a lista mostra, com
  andamento, Parar, confirmação acima de 50 notas e resultado em palavras: o que mudou de-para, quantas estavam iguais e,
  de cada falha, o que fazer); "Histórico na Sefin" no detalhe da nota; "Pedir análise fiscal do cancelamento" (mesmo
  diálogo do cancelamento, oferecido também quando a Sefin recusa o cancelamento por prazo, E0822; o pedido sem
  resposta é conferido, não reenviado às cegas); Consultar pela série e número da
  DPS; e, para a nota recebida (de outro emitente, com o emitente da configuração como tomador), "Confirmar que o serviço
  foi prestado" e "Recusar esta nota". `rustnf-app`: `atualizar_lista` (a conferência em lote com acompanhamento e parada)
  e `marcar_analise_fiscal` pública. O emissor de demonstração responde consulta de DPS e de evento e registra eventos por
  roteiro (`--evento`). Testados com a demonstração e com a janela no ambiente de teste do GPUI: **nenhuma consulta nem
  evento real foi feito pela interface**.
* Correção: quando a resposta do registro de um evento se perdia, a biblioteca só olhava a sequência 1 do tipo e dava
  por registrado um pedido novo de um tipo que já tinha evento (o 101103 depois de um 105105, por exemplo). Agora ela
  percorre as sequências do tipo e só aceita o evento que traz o mesmo `dhEvento` do pedido; não achando, devolve
  "pendente" para reenviar o mesmo pedido.
* `rustnf-app`: dependência direta de `tokio` (só o relógio, para o intervalo entre as consultas); a interface de
  desktop e as demais faces usam o executor de quem chama.

## 0.4.0 - 2026-11-25

Ao atualizar: a configuração nova (`aliquota_iss`) é opcional e vazia por padrão, e a prévia do IBS/CBS só muda no
empate exato de arredondamento (veja abaixo).

* Nova nota: "Buscar endereço pelo CEP" preenche logradouro, bairro e município (código IBGE) do tomador. Só no
  clique: o CEP vai ao ViaCEP e, se ele não responder, à BrasilAPI; sem resposta, o endereço é preenchido à mão. Não
  traz dependência nova (o cliente HTTP já era o da Sefin).
* Quem já emitia por outro sistema continua a numeração de lá: `rustnf notas numero --proximo <N>` ou, na interface,
  Configurações > Notas e DANFSe > "Continuar deste número". A série passa a seguir do número informado; a
  numeração só anda para a frente (um número já usado faria a Sefin devolver a nota antiga). Sem `--proximo`, o
  comando mostra a próxima DPS da série.
* ISS: alíquota padrão no `[emitente]` (`aliquota_iss`, vazio = não informar), que completa a DPS só onde ela leva
  a alíquota (ISS tributável, sem regime especial, fora do MEI e, para ME/EPP, com ISS retido). Na interface, o campo
  fica em Configurações > Emitente, aparece como dica na Nova nota, e o resumo de valores mostra o ISS estimado (ou
  "calculado pela Sefin" sem alíquota conhecida); o ISS retido sai do valor líquido.
* Interface de desktop pelo teclado: o Tab leva a tela até o campo que ganha o foco (antes ele podia ficar fora de
  vista), PageUp/PageDown rolam a tela mesmo com o foco num campo, e as setas e Ctrl+Home/Ctrl+End rolam quando o
  foco não está num campo. Na lista de notas as setas continuam andando pela lista.
* Retorno E0008 da Sefin (hora de emissão depois da hora de processamento) ganha a dica de acertar o relógio ou
  aumentar `folga_relogio_s`.
* Prévia do IBS/CBS: a leitura de alíquota ou redução com mais de 4 casas passa a arredondar "meio para o par", como
  os valores da prévia e a calculadora oficial; só muda no empate exato (ex.: `0,00005`).
* `rustnf completar <shell>`: imprime o script que completa comandos e opções com Tab no PowerShell, bash, zsh,
  fish ou elvish (veja "Linha de comando" no README).
* Dependência `url` 2.5.8 -> 2.5.9 (RUSTSEC-2026-0592, estouro de pilha em `Url::origin()`; chega pela interface
  de desktop).
* Dependências: atualização semanal proposta pelo Dependabot, agrupada, sempre passando pelo CI antes de entrar; o
  kit da interface de desktop continua sendo trocado à mão.
* Versão mínima do Rust declarada no `Cargo.toml` (`rust-version = "1.92"`) e conferida no CI, que compila o
  workspace nessa versão além do Rust estável.
* Exemplo da biblioteca: `cargo run -p rustnf --example montar_e_assinar --features cert_a1_teste` monta uma DPS a
  partir do pedido em JSON, assina com um certificado A1 de teste e confere a assinatura, sem rede.
* CI: documentação gerada com aviso virando erro, o exemplo da biblioteca roda, e o histórico inteiro passa pelo
  gitleaks (binário oficial conferido pelo SHA-256); as ações do GitHub foram para as versões em Node.js 24.
* Release: cada arquivo publicado ganha um atestado de procedência do GitHub, conferível com
  `gh attestation verify <arquivo> --repo Admnwk/rustnf`.
* Dependências `roxmltree` 0.21 e `qrcode` 0.15 (os DANFSe do contrato saem byte a byte iguais aos da 0.3.0) e correções
  de `clap`, `regex`, `toml`, `keyring-core` e `x509-cert`

## 0.3.0 - 2026-11-21

Atenção ao atualizar: a emissão passa a recusar o pedido com campo de nome errado (veja "Mudança de comportamento"
abaixo); a API HTTP e o MCP passam a usar a pasta de notas e o `[emitente]` da configuração, como a linha de comando.

* A API HTTP e o MCP passam a emitir e a cancelar pelo mesmo caminho da linha de comando e da interface. Em
  `POST /emitir` e em `emitir_nfse`, o `[emitente]` da configuração completa o que o pedido não traz e, com
  `[notas].pasta`, o número da DPS pode faltar (vale o próximo da série) e a nota autorizada é guardada na pasta; a
  resposta ganha `guardada`, `numero_dps`, `aviso` e `recuperada_difere`, como no `rustnf emitir`. Em `POST /cancelar`
  e em `cancelar_nfse`, o cancelamento registrado marca a nota na pasta, e a recusa de um cancelamento repetido é
  conferida na Sefin antes de virar erro. Antes, uma nota emitida pelo servidor não entrava na pasta nem na
  numeração. Sem `[emitente]` e sem pasta de notas na configuração, nada muda.
* O servidor emite uma nota por vez: duas emissões simultâneas não pegam mais o mesmo número de DPS.
* `POST /calcular` e `calcular_cbs_ibs` usam as `[[aliquotas]]` da configuração quando o pedido não traz
  `publicadas`, como o `rustnf calcular` já fazia.
* MCP: ferramenta nova `consultar_nfse` (consulta pela chave de acesso), só com `--permitir-emissao` e o Bearer, como
  o `GET /nfse/{chave}` da API HTTP.
* Linha de comando, o que a interface de desktop já fazia e faltava nela:
  * `rustnf certificado mostrar`: titular, documento, emissor, validade, dias restantes e avisos do certificado A1,
    sem usar a rede; código de saída 3 quando ele não assina hoje, para servir a um aviso agendado;
  * `rustnf sefin testar`: uma chamada real à Sefin Nacional (a consulta de uma chave que não existe) que diz se a
    conexão e o certificado foram aceitos;
  * `rustnf danfse --chave <chave>`: o DANFSe de uma nota da pasta de notas, a partir do XML guardado, com a marca de
    cancelada quando a nota está cancelada na pasta;
  * `rustnf notas listar` com `--de`, `--ate`, `--situacao`, `--busca` e saída `--csv` para planilha;
  * `rustnf notas exportar --mes AAAA-MM --para <pasta>`: copia os XML do mês e a lista em CSV, para a contabilidade;
  * `rustnf notas reindexar`: refaz o índice da pasta de notas a partir dos XML guardados, guardando o índice anterior
    ao lado.
* **Mudança de comportamento:** campo de nome errado no pedido da DPS deixa de ser ignorado em silêncio. A
  **emissão recusa** o pedido com campo que a DPS não conhece, antes de abrir o certificado e de qualquer envio: em
  `rustnf emitir` (código 3; `--ignorar-desconhecidos` emite mesmo assim, sem o campo, e `--estrito` continua aceito),
  em `POST /emitir` (422; `?estrito=false` emite sem o campo) e em `emitir_nfse` (`isError`). `rustnf dps montar` e
  `dps conferir`, `/dps/conferir` e `/dps/montar` e `conferir_dps` avisam e devolvem a lista em
  `campos_desconhecidos`; com `--estrito` ou `?estrito=true`, também recusam.
* `rustnf dps esquema` imprime o JSON Schema do pedido da DPS (`--emissao` para o do `emitir`).
* Interface de desktop:
  * correção na busca da tela Notas: um nome de tomador comprido com número no meio ("Clínica 24 Horas ...") era
    tomado por chave de acesso e não achava nada. A busca passa a usar a mesma regra da linha de comando: só é chave
    o texto que começa pelos 7 dígitos do município;
  * "Abrir a pasta", na tela Notas, mostra a pasta de notas no gerenciador de arquivos;
  * "Copiar o XML", no detalhe da nota, põe o XML inteiro na área de transferência;
  * Ctrl+Shift+D descarta, nas Configurações, o que foi alterado e não foi salvo (o botão "Descartar" já existia; a
    ação não tinha tecla);
  * período na tela Notas ("Todo o período", "Este mês", "Mês passado", "Este ano"), junto com a busca e o filtro;
  * "Exportar a lista", na tela Notas: grava numa pasta escolhida o XML de cada nota da lista e a lista em CSV;
  * a coluna DPS da lista não quebra mais um número de DPS longo em duas linhas: o meio dá lugar a reticências;
  * tomador já usado: na Nova nota, ao digitar o CPF ou CNPJ completo de quem já recebeu nota, os campos vazios do
    tomador (nome, inscrição municipal, e-mail, telefone) e o endereço vêm da nota mais recente dele na pasta de
    notas, com um aviso de qual nota. O que a pessoa já digitou fica; com parte do endereço digitada, o endereço não
    é mexido.
* `rustnf-gui.exe` ganha ícone (o da janela e o do arquivo) e a versão nas propriedades do arquivo (aba "Detalhes"),
  gerada a partir da versão do pacote. O CI e o fluxo de release conferem os dois no executável, e a release só sai
  se a versão gravada for a da tag.
* Biblioteca: a NFS-e lida (`nfse::leitura::Nfse`) traz também a inscrição municipal, o e-mail, o telefone e o
  endereço nacional do tomador (`tomador_im`, `tomador_email`, `tomador_fone`, `tomador_cep`, `tomador_municipio`,
  `tomador_logradouro`, `tomador_numero`, `tomador_complemento`, `tomador_bairro`). O JSON de `emitir` e de
  `consultar` (linha de comando, API HTTP e MCP) ganha esses campos em `nfse`.
* Biblioteca: `Certificado::resumo` (e `resumo_de_agora`) devolve o que se mostra de um certificado aberto, com o CPF
  mascarado. Camada de aplicação: `notas::Filtro`, `notas::csv`, `Notas::registro`, `Notas::exportar` e
  `Notas::reindexar`.

## 0.2.0 - 2026-11-21

* DANFSe sem o Typst: o PDF passa a ser escrito direto pelo `krilla` (feature `danfse`), a partir da mesma lista de
  operações de desenho que `danfse::dados` já devolvia. O JSON de `dados` não mudou e o leiaute é o mesmo; o texto
  segue selecionável e copiável (Liberation Sans embutida em subconjunto), e a mesma entrada passa a gerar sempre os
  mesmos bytes. A diferença visível é só o contorno das letras: o desenho não aplica mais o kerning do Typst. A
  árvore de dependências da biblioteca com `sefin` e `danfse` caiu de 387 para 207 crates: o DANFSe acrescentava 215
  e passa a acrescentar 35 (o `Cargo.lock` do workspace foi de 1044 para 935). No `deny.toml` saíram cinco exceções
  de segurança que só existiam por causa do Typst (duas do `quick-xml` e três de crates sem mantenedor) e duas
  licenças que nenhuma dependência usa mais. Medido numa compilação de release para Windows: `rustnf.exe` foi de
  48,9 MB para 14,5 MB, `rustnf-gui.exe` de 71,1 MB para 39,7 MB, e gerar um DANFSe pela linha de comando foi de
  cerca de 500 ms para cerca de 180 ms.
* Documentação em português com acentos (README, este arquivo, guia de contribuição, política de segurança, roadmap,
  fontes, NOTICE e modelos de issue). O README ganhou o passo a passo de emissão e passou a dizer a versão mínima do
  Rust (1.92) no lugar de "edição 2021".

## 0.1.0 - 2026-11-21

Primeira versão pública.

* Entrega: o CI passa a compilar e testar a interface de desktop no Windows (job `interface`); novo fluxo `release`
  que, com uma tag de versão, monta `rustnf.exe` e `rustnf-gui.exe` (Windows, com a biblioteca C dentro do executável:
  quem baixa não precisa instalar nada) e `rustnf` (Linux), confere as dependências dos executáveis, calcula os
  SHA-256 e abre a release como rascunho. README com as telas e a instrução de quem baixa pronto.
* Novo crate `rustnf-app` (`crates/rustnf-app`): a camada de aplicação, sem tela, sem servidor e sem `clap`, que a linha
  de comando e qualquer interface de desktop compartilham. Recebeu `nucleo`, `emissao`, `segredo` e o erro (sem o status
  HTTP, que ficou no binário); ganhou:
  * `config`: arquivo de configuração TOML único (`[emitente]`, `[sefin]`, `[notas]`, `[danfse]`, `[servidor]`,
    `[[aliquotas]]`), com padrão em tudo, campo desconhecido recusado, conferência dos valores (erro com seção e
    campo), gravação atômica e a completude do pedido da DPS com o `[emitente]`. Não há campo de senha nem de token;
  * `cofre`: trait `Cofre`, o cofre do sistema (Gerenciador de Credenciais, no Windows) e um cofre em memória para
    teste;
  * `notas`: pasta de notas sem banco (`<AAAA>/<MM>/<chave>.xml`, `indice.json`, `estado.json`) com numeração da DPS
    que só avança em nota autorizada ou recuperada;
  * `pedido`: o fluxo de emitir e cancelar com a configuração e a pasta de notas.
* Binário `rustnf`: opção global `--config`; precedência opção > variável de ambiente `RUSTNF_*` > arquivo > padrão em
  todo parâmetro; `--ambiente`, `--pfx` e os ajustes de `serve` passam a poder vir do arquivo; a senha do certificado,
  na falta de `--senha-env` e `--senha-stdin`, vem do cofre do sistema (continua impossível passá-la por argumento);
  `emitir` completa o pedido com o `[emitente]`, usa o próximo número da pasta de notas e guarda a nota autorizada;
  `cancelar` marca a nota como cancelada; `calcular` usa as `[[aliquotas]]` quando o JSON não traz `publicadas`.
  Comandos novos: `config mostrar`, `config caminho`, `senha guardar`, `senha apagar` e `notas listar`. Sem arquivo
  de configuração e sem as opções novas, o comportamento é o de antes.
* Assinatura da DPS e dos eventos: o padrão passa a ser RSA com SHA-256 (era SHA-1). O SHA-1 continua disponível:
  `--assinatura sha1`, `RUSTNF_ASSINATURA=sha1`, `[sefin] assinatura = "sha1"` ou, na biblioteca, o campo
  `ClienteNfse::algoritmo`. A conferência de assinaturas continua aceitando SHA-1, SHA-256 e SHA-512.
* Novo crate `rustnf-gui` (`crates/rustnf-gui`): a interface de desktop, em GPUI (`gpui-kit` =0.10.0), só para Windows nesta
  versão (fora do Windows o executável avisa e sai com código 2). Lê e grava o mesmo arquivo de configuração da linha de
  comando e guarda a senha do certificado no cofre do sistema. Faz o primeiro uso em três passos, mostra o Início e as
  Configurações (emitente, Sefin Nacional, certificado, senha, notas, DANFSe, alíquotas, tema), testa o certificado e a
  conexão com a Sefin e mostra sempre o ambiente (Produção ou Produção restrita) e o estado do certificado. Ainda não
  emite, consulta nem cancela nota. A camada `modelo` (estado dos formulários, máscaras, conferência campo a campo) não
  depende de janela e é testada em qualquer sistema.
* `rustnf-gui`: nova tela **Nova nota** (Ctrl+N; botão "Emitir uma nota" no Início): formulário do caso comum (tomador,
  serviço com busca na Lista Nacional, valores, ISS, tributos federais e IBS/CBS) com a sugestão de NBS, `cIndOp` e
  `cClassTrib` pela correlação do Anexo VIII, conferência ao vivo (própria e da biblioteca, cada recusa no campo da tela),
  painel fixo com pendências, valor líquido e prévia do IBS/CBS, rascunho automático em `rascunho.json` na pasta de notas,
  confirmação com o ambiente em destaque (em produção, com marcação explícita) e emissão fora da tela com pedido
  congelado: "Tentar de novo" reenvia o mesmo pedido e "Desistir" avisa que a nota pode ter sido autorizada; nota
  recuperada com dados diferentes dos do formulário é avisada e o formulário fica para emitir de novo. A senha, se
  não estiver no cofre, é pedida para aquela emissão e não é guardada. Feature `demonstracao` (desligada por padrão) e
  exemplo `demonstracao`: a mesma janela com um emissor sem rede. Dependências novas do crate: `serde`, `serde_json` e
  `async-trait` (já usadas pelo resto do workspace).
* `rustnf-app`: `pedido::emitir_pedido_completo` e `pedido::Emitida` devolvem o resultado do cliente como dado tipado
  (rejeição com código, descrição e complemento), e `atomico::gravar` passou a ser público. Nota recuperada (já existia
  na Sefin com a mesma série e o mesmo número de DPS) é comparada com o pedido: `Emitida::diferencas` e, na resposta de
  `emitir_pedido` (linha de comando, HTTP e MCP), `recuperada_difere` dizem em que ela difere; vazio ou ausente quando a
  nota é a do pedido.
* `rustnf-gui`: novas telas **Notas** (Ctrl+L), **Consultar** (Ctrl+K) e **Prévia** (Ctrl+P). Notas lista a pasta de notas
  (busca por texto, filtro por situação, lista virtual, atualização sozinha) e mostra o detalhe da nota lido do XML, com
  "Abrir o DANFSe" (gravado ao lado do XML e aberto no programa padrão), "Mostrar na pasta", **cancelar** (motivo e
  justificativa dentro dos limites da biblioteca, confirmação explícita em produção, desfechos registrado, rejeitado e sem
  resposta, com "Tentar de novo" e "Conferir na Sefin") e "Usar como modelo" (a Nova nota recebe os dados da nota).
  Consultar busca a nota pela chave de acesso (conferida antes, mostrada em grupos), confere se a nota devolvida é a
  pedida e se tem cancelamento registrado, e guarda na pasta de notas a nota do emitente. Prévia é a calculadora avulsa do
  IBS e da CBS, sem certificado nem pasta. A senha do certificado, quando não está no cofre, é pedida pelo mesmo diálogo
  para emitir, cancelar e consultar. A demonstração passa a consultar e cancelar (`--cancelamento`).
* `rustnf-app`: `Emissor::cancelada` (a nota tem o evento de cancelamento registrado?), `emissao::consultar_completa`,
  `pedido::cancelar_pedido_completo` e `pedido::Cancelada` (o resultado do cancelamento como dado tipado; `cancelar_pedido`
  continua devolvendo o JSON de sempre), `Notas::caminho_do_xml_guardado` e `Notas::guardar_danfse` (o PDF fica ao lado do
  XML e não entra no índice nem na numeração).
* Cancelamento recusado por repetição: se a nota já tem o cancelamento registrado (envio anterior sem resposta, ou feito em
  outro lugar), `cancelar_pedido` e `cancelar_pedido_completo` devolvem `registrado` com `recuperada`, marcam a pasta e
  levam as mensagens da recusa em `alertas`. Antes, a nota já cancelada aparecia como cancelamento recusado.
* Configuração: nova seção `[interface]` com `tema` (`sistema`, `claro` ou `escuro`).
* `rustnf-app`: novo módulo `certificado` (abrir o A1 e montar o cliente da Sefin, antes dentro da linha de comando) e
  `cofre::cofre_do_ambiente` (a escolha do cofre por `RUSTNF_COFRE`), compartilhados pela linha de comando e pela
  interface. O comportamento da linha de comando não mudou.
* Biblioteca: `rustnf::danfse::municipio::buscar` agora é pública (código IBGE de 7 dígitos -> nome e UF, pela tabela
  embutida).
* Dependências novas: `toml`, e, só no Windows, `keyring-core` e `windows-native-keyring-store` (todas MIT OR
  Apache-2.0).

* Biblioteca `rustnf`:
  * `nfse`: DPS do leiaute 1.01 (produção) e da produção restrita (NT 009), com as regras do Anexo I conferidas antes
    do envio (entre elas a forma do `totTrib` por regime do Simples Nacional: E0710, E0712 e E0713); pedido de evento;
    leitura da NFS-e, do evento e das mensagens de retorno, com dica para E0037 e E0312; Lista Nacional de serviços;
    correlação do Anexo VIII; `agora_com_folga` para o `dhEmi` (E0008).
  * `nfse::sefin` (feature `sefin`): cliente da Sefin Nacional com mTLS e o A1 só em memória, emissão idempotente,
    consultas, cancelamento e eventos.
  * `assinatura`: XMLDSig com C14N própria e certificado A1 (`.pfx` ou PEM).
  * `reforma`: tabela de CST/cClassTrib, cIndOp, atividades do Simples Nacional e alíquotas 2026-2033.
  * `reforma::previa`: base de cálculo (regime regular e Simples Nacional) e IBS/CBS de um serviço, refazendo a conta
    da calculadora da Receita Federal: decimal exato, um arredondamento por número publicado, "meio para o par".
  * `danfse` (feature `danfse`): DANFSe em PDF (NT 008) a partir do XML da NFS-e autorizada, com o Typst embutido, a
    Liberation Sans (SIL OFL 1.1) e o logotipo da NFS-e. Veja o `NOTICE`.
  * `chave_dfe`: chave de acesso de 50 posições da NFS-e e validação de CPF e CNPJ (numérico e alfanumérico).
* Binário `rustnf` (crate `rustnf-cli`): `dps montar`, `dps conferir`, `calcular`, `danfse`, `emitir`, `consultar`,
  `cancelar` e `serve`. A senha do certificado só entra por variável de ambiente ou stdin. Códigos de saída: 0 ok,
  2 uso ou entrada, 3 recusa de regra, 4 rede ou Sefin, 1 o resto.
* API HTTP (`rustnf serve`): `/health`, `/calcular`, `/dps/conferir`, `/dps/montar`, `/danfse`; `/emitir`,
  `/cancelar` e `/nfse/{chave}` só com `--permitir-emissao` e Bearer de no mínimo 32 caracteres. Escuta em
  `127.0.0.1`, sem CORS, com teto de corpo e tempo limite.
* MCP em `POST /mcp` (Streamable HTTP, resposta JSON, sem estado): ferramentas `calcular_cbs_ibs`, `conferir_dps`,
  `montar_dps`, `gerar_danfse`, mais `emitir_nfse` e `cancelar_nfse` com emissão e Bearer.
* Teste de higiene (`tests/higiene.rs`): termos, endereços, CPF/CNPJ, dependências e aviso da licença em cada `.rs`,
  nos arquivos e nas mensagens de commit. `cargo deny` para licenças e avisos de segurança; `gitleaks` com a
  configuração da raiz.
* Licença: Mozilla Public License 2.0 (`LICENSE`).
