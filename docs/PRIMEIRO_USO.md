# Primeiro uso

Este guia é para quem quer só baixar o programa e emitir notas por ele, sem linha de comando. A referência
completa está no [README](../README.md).

O rustnf **não é software oficial** e a responsabilidade pelo uso em produção é de quem o opera. Por isso o caminho
abaixo começa sempre no ambiente de teste, onde a nota não tem valor fiscal.

## 1. O que você precisa

* Um computador com **Windows 10 ou 11** (64 bits). O programa (`rustnf-gui.exe`) só existe para Windows.
* O **certificado digital A1** da empresa (o arquivo `.pfx`) e a senha dele. O certificado A3 (cartão ou token) não é
  usado.
* Para a NFC-e (cupom do Caixa) com o QR Code versão 2: o **CSC** e o número dele (`idCSC`), que se pegam no portal da
  SEFAZ da sua UF. O QR Code versão 3, o padrão, não usa CSC.

## 2. Baixar

1. Abra a [versão mais recente](https://github.com/Admnwk/rustnf/releases/latest) e baixe o `.zip` para Windows.
2. Se quiser conferir que o arquivo é o publicado: no PowerShell, `Get-FileHash arquivo.zip -Algorithm SHA256` e
   compare com o `SHA256SUMS.txt` da mesma página.
3. Descompacte numa pasta sua. Não há instalador e não é preciso instalar mais nada.
4. Abra o `rustnf-gui.exe`. O executável não tem assinatura de código: no primeiro uso o Windows pode mostrar
   "O Windows protegeu o computador". Clique em **Mais informações** e depois em **Executar assim mesmo**.

## 3. Configurar (uma vez)

No primeiro uso o programa pede três passos:

1. **Emitente**: os dados da empresa que emite.
2. **Certificado**: o arquivo `.pfx` e a senha. O botão **Testar certificado** abre o arquivo sem ir à internet. A senha
   fica no Gerenciador de Credenciais do Windows, nunca no arquivo de configuração.
3. **Pasta das notas**: onde ficam os XML, os PDF e a numeração. Guarde um backup dela.

Para a NF-e e a NFC-e, complete em **Configurações** a seção **NF-e** (UF, inscrição estadual, regime e endereço) e,
para o cupom, a seção **NFC-e**. Sem inscrição estadual, deixe o campo vazio: o programa explica o que muda.

## 4. Emitir em teste

O selo no alto da janela mostra o ambiente. No começo ele é sempre o de teste: **Produção restrita** na NFS-e e
**Homologação** na NF-e e na NFC-e. Nesses ambientes a nota não vale.

* **NFS-e (serviço)**: **Nova nota**, preencha o tomador, o serviço e os valores. Quando o painel ao lado disser "Tudo
  certo", clique em **Emitir nota**.
* **NF-e (venda de mercadoria)**: **Nova nota**, escolha **NF-e** e siga os cinco passos (para quem, o que vendeu, como
  recebeu, como entrega, conferir e enviar). O programa escolhe os termos fiscais pelas respostas e mostra o que
  escolheu.
* **NFC-e (cupom)**: **Caixa**. Busque o produto, lance o pagamento e emita com Ctrl+Enter.

A nota autorizada aparece em **Notas**, onde se abre o PDF (DANFSe, DANFE ou cupom), se cancela e se confere.

## 5. Quando a SEFAZ recusa

O programa mostra o motivo e o código que a SEFAZ devolveu e, logo abaixo, o guia:

* **O que houve** e **o que fazer**, em palavras;
* **Onde**: o produto e o campo a corrigir;
* a **fonte** da orientação (o Manual de Orientação do Contribuinte ou a Nota Técnica).

Na recusa comum o número da nota continua livre: corrija e envie de novo, sem criar outra nota. Quando o caminho é outro
(por exemplo, uma nota já autorizada com o mesmo número), o guia diz qual.

No passo **Conferir e enviar** da NF-e, o programa também avisa quando uma regra nova, que entra nos próximos 60 dias,
vai recusar a nota: emita antes da data ou ajuste a nota.

## 6. Se a internet cair no meio

**Não emita outra nota no lugar.** A nota fica pendente e o botão **Retomar** consulta a SEFAZ pela mesma nota: se ela
foi autorizada, fica autorizada; se não chegou, o programa reenvia a mesma. No Caixa, com a SEFAZ fora do ar antes do
envio, o cupom sai em contingência e o programa diz até quando ele tem de ser transmitido.

## 7. Passar para produção

Só depois de tudo certo em teste, troque o ambiente em **Configurações**. A partir daí cada nota tem valor fiscal, e o
programa pede a marcação **"Entendo que a nota tem efeito fiscal"** antes de enviar.

## 8. Atualizar para uma versão nova

A versão nova não apaga nada do que você já tem. Três coisas ficam **fora** da pasta do programa, e a versão nova as
encontra sozinha:

* a **configuração** (emitente, certificado, ambiente): no arquivo `%APPDATA%\rustnf\rustnf.toml`;
* a **senha do certificado**: no Gerenciador de Credenciais do Windows;
* as **notas** (XML, PDF e numeração): na pasta das notas que você escolheu no passo 3.

Para atualizar:

1. **Faça um backup da pasta das notas** (copie a pasta inteira para outro lugar).
2. Feche o programa.
3. Baixe o `.zip` da [versão mais recente](https://github.com/Admnwk/rustnf/releases/latest) e, se quiser, confira o
   SHA-256 como no passo 2.
4. Descompacte numa pasta nova, ao lado da antiga, e abra o `rustnf-gui.exe` dela.
5. Confira que as notas aparecem em **Notas** e que o ambiente no alto da janela é o de sempre. Depois disso, pode
   apagar a pasta do programa antigo, **se a pasta das notas não estiver dentro dela**. Nunca apague a pasta das notas.

Uma nota que ficou pendente na versão antiga continua na pasta: use **Retomar** na versão nova, nunca emita outra no
lugar. Depois de usar a versão nova, não volte para a antiga: ela pode não ler o que a nova gravou na pasta.

No Android, a versão nova do APK instala por cima da anterior e mantém a empresa, o certificado, as notas e os clientes
e serviços salvos ([Android](ANDROID.md)).

## Ajuda

Conte como foi pelo modelo **"Relato de emissão"** na aba Issues do repositório: o relato de quem conseguiu vale tanto
quanto o de quem achou erro. Não ponha CPF, CNPJ, chave de nota nem dado de cliente no relato.
