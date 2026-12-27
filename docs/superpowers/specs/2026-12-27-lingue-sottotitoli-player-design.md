# Traduzioni, sottotitoli e player per lingua: design

**Data:** 2026-12-27. **Stato:** approvato il 2026-12-27.

## Perché

Le funzioni per più lingue e per i sottotitoli ci sono, ma non si trovano. Le lingue sono in
File › Translation. I sottotitoli sono sparsi fra scheda contestuale Audio/Video, Properties ›
More…, scheda AI, menu della timeline e finestra Languages. Una slide senza audio non può avere
sottotitoli. Il player è uno solo per tutte le lingue. L'autore deve poter gestire tutto da posti
ovvi, senza sapere come il corso salva i dati.

## Obiettivi

1. Un posto solo per le traduzioni e uno solo per i sottotitoli, entrambi nella scheda **Slides**.
2. Cambiare la lingua mostrata dall'editor con un globo in basso a destra.
3. Sottotitoli di un audio, di un video o della slide intera, gestiti allo stesso modo.
4. Player diverso per lingua, impostando solo le differenze.
5. Tradurre solo ciò che serve. Chi vuole solo sottotitoli e player in un'altra lingua non deve
   vedere le slide come lavoro mancante.

**Non obiettivi:** sottotitoli legati alla timeline di un layer (gli audio e i video dei layer li
hanno già); layout delle slide diverso per lingua; regole del corso diverse per lingua; traduzione
automatica senza una sorgente AI configurata dall'autore.

**Sarebbe un fallimento se** restassero due posti che modificano la stessa cosa, se l'autore dovesse
scegliere "come salvare" un sottotitolo, o se cambiare lingua cambiasse il valore del corso.

## Vincoli

- Regole di `DESIGN.md`, "The Three Rules of a Busy Screen", e di `docs/ui/`. Finestre con `Dialog`.
- Ogni modifica passa da un comando dell'engine e si annulla. Un solo runtime (`coursecraft-logic`).
  Prima le specifiche: `triggers.md`, `course-model.md`. Testi con `tl!`.
- I corsi esistenti si aprono e suonano come prima. Un corso che non usa i campi nuovi resta
  identico byte per byte.

## Strade considerate

| Scelta | Alternative | Decisione |
|---|---|---|
| Posto dei sottotitoli | Pannello in basso: sempre in vista, ma basso. Finestra grande: più spazio per molte lingue, ma copre la slide | **Finestra grande** (scelta dal proprietario). Mostra la slide in anteprima, così non serve vedere quella sotto |
| Player per lingua | Solo le differenze: le altre voci seguono la lingua principale. Copia completa: più libera, ma ogni modifica va ripetuta | **Solo le differenze** (proposta, non corretta dal proprietario) |

## Parte 1. Traduzioni

**Ribbon.** Scheda Slides, gruppo nuovo **Languages and Captions**: due pulsanti grandi,
**Translations** (globo) e **Captions** (CC).

**Finestra Translations.** Sostituisce la finestra Languages e raccoglie le voci di
File › Translation. Categorie a sinistra, come la finestra Player. Chi apre dal menu File trova una
sola voce, **Translations…**.

```
Lingue            │ Italiano (principale)
Testi (12)        │ English    88%   [Mostra] [Rimuovi]
Immagini e media  │ Français   40%   [Mostra] [Rimuovi]
Player            │
Importa/Esporta   │ [+ Aggiungi lingua]
```

- **Lingue:** elenco con la percentuale tradotta, nome visto dallo studente, Mostra, Rimuovi (chiede
  conferma), Aggiungi.
- **Testi:** filtro Da tradurre / Tutti. Il numero conta quelli da tradurre. Resta "Ancora giusta"
  per una traduzione il cui testo principale è cambiato. **Traduci con AI** sta qui.
- **Immagini e media:** file diversi per lingua. La voce dei sottotitoli non è più qui: un
  collegamento apre la finestra Captions sul clip giusto.
- **Player:** dice quante voci sono diverse per lingua e apre la finestra Player su quella lingua.
- **Importa/Esporta:** XLIFF e CSV, come oggi.
- Sopra Testi, Immagini e Player c'è la scelta della lingua.

**Che cosa si traduce.** Ogni lingua ha quattro caselle:

| Casella | Contiene |
|---|---|
| **Testi delle slide** | tutto ciò che si legge sulla slide, domande e testi alternativi compresi |
| **Immagini e media** | immagini, audio, video e copertine dei video sulle slide |
| **Player** | etichette, titoli di corso, scene e slide nel menu e nella barra, menu proprio, pulsanti propri, risorse con i loro file, glossario, e le differenze della Parte 3 |
| **Sottotitoli** | sottotitoli di clip e slide, e le note mostrate come trascrizione |

Il titolo di una slide e la sua casella di titolo si traducono insieme, come oggi, solo quando Testi
delle slide e Player sono accesi entrambi. Aggiungi lingua le mostra già tutte accese e si cambiano quando si vuole.

```
Aggiungi lingua:  [English ▾]
Cosa vuoi tradurre?
[ ] Testi delle slide   [ ] Immagini e media   [x] Player   [x] Sottotitoli
Le slide restano in Italiano.
```

- Una parte spenta non è "da tradurre": non entra nella percentuale, nei conteggi, nei segni sulla
  slide né negli avvisi. Allo studente mostra la lingua principale.
- Spegnere una parte non cancella nulla: le traduzioni già fatte restano da parte e tornano
  riaccendendola.
- Si può partire anche dal fondo. **+ Lingua** nella finestra Captions e la scelta di una lingua nella
  finestra Player aggiungono la lingua con accesa solo quella parte. Nessun ordine obbligato.
- **Solo Sottotitoli:** la lingua si sceglie nel menu dei sottotitoli e non compare nel globo dello
  studente, perché nient'altro cambierebbe. **Player, Slide o Immagini accesi:** compare nel globo.
- Quando le slide restano nella lingua principale, il lettore di schermo legge i loro testi con la
  voce di quella lingua, e i testi del player con la voce della lingua scelta.
- Le risposte scritte si valutano nella lingua in cui si vedono le slide.
- Il corso mostrato ha quindi due lingue: quella del player e quella delle slide, quasi sempre uguali.
  `Player.Language` e `Player.RightToLeft` dicono quella del player, scelta dallo studente. Barra e
  menu si specchiano secondo la lingua del player, i testi della slide secondo la loro.
- Le lingue che esistono già hanno tutto acceso e si comportano come prima.
- Una lingua che oggi esiste solo come sottotitolo di un clip compare nella finestra come lingua con i
  soli Sottotitoli. Il corso non viene riscritto finché l'autore non la modifica.
- Ovunque si chieda "il corso ha più lingue?" (globo dell'editor e dello studente, scelte di Publish)
  non contano quelle con i soli Sottotitoli.
- Sottotitoli spenti: quella lingua sparisce anche dal menu dei sottotitoli.
- **Pacchetti:** "uno per lingua" salta le lingue con i soli Sottotitoli. I loro sottotitoli entrano in
  tutti i pacchetti, come oggi.

**Globo.** `🌐 Italiano ▾` all'estremità destra della barra di stato. Compare quando il corso ha
almeno due lingue, contate come sopra. L'elenco cambia la lingua della slide e dell'anteprima; l'ultima voce apre
Translations. Nelle finestre strette resta il solo globo, non sparisce.

## Parte 2. Sottotitoli

**Finestra Captions.** 1160×700 dove lo schermo lo permette, ridimensionabile.

```
‹ Slide 3: Benvenuto ›  │ [anteprima della slide con il sottotitolo]
Tutta la slide     –    │ ▶ ───●──────────────  0:03 / 0:12
♪ intro.mp3        ✓    │ Inizio  Fine   Italiano    English
▶ demo.mp4         ⚠    │ 0:00    0:02   Benvenuti   Welcome
                        │ 0:02    0:05   Iniziamo    [manca]
[Riempi da ▾] [Importa] [Esporta ▾] [+ Lingua]     [Annulla] [Salva]
```

- **Origini** a sinistra: "Tutta la slide", poi gli audio e i video della slide e dei suoi layer.
  Segni: nessuno, completi, qualcosa manca. Le frecce in alto passano da una slide all'altra.
- **Tabella:** una riga per sottotitolo, una colonna per lingua. Con molte lingue si sceglie quali
  mostrare; la principale resta sempre. Aggiungi, dividi, unisci, elimina e ordina righe; Inizio e
  Fine si prendono anche dal punto in cui si è fermi.
- **Tempi scritti una volta sola** per tutte le lingue che usano lo stesso audio. Una lingua con un
  audio suo, o con un file importato che ha altri tempi, ha tempi propri: si modifica da sola, con
  un avviso e **Usa i tempi della principale**, che abbina riga per riga e chiede conferma se il
  numero di righe è diverso.
- **Riempi da:** trascrizione dell'audio (solo desktop, come oggi), note della slide (divise in frasi
  sulla durata, solo per "Tutta la slide"), traduzione AI delle celle che mancano.
- **Importa/Esporta:** WebVTT e SRT, nella lingua scelta.
- **Manca / da rivedere:** una cella vuota è segnata; una traduzione il cui testo principale è
  cambiato dopo è segnata e si conferma. Allo studente una riga che manca non mostra nulla. Il
  controllo del corso avvisa.
- **+ Lingua:** anche una lingua che il corso non ha. Si aggiunge con la sola parte Sottotitoli
  accesa (vedi "Che cosa si traduce").
- **Salva** è un solo passo di annullamento per tutto ciò che è cambiato nella finestra. Annulla,
  Esc e × chiedono prima di perdere modifiche.

**Gli altri accessi** restano come scorciatoie alla stessa finestra, già sul clip giusto: scheda
contestuale Audio/Video (un pulsante **Captions**), riga di Properties (quali lingue ci sono e
**Modifica…**), scheda AI e menu della timeline. Spariscono le copie dei comandi Importa, Esporta,
Elimina e le righe delle lingue in Properties › More….

**Dove si salva.** L'autore non lo vede mai.
- Lingua principale di un clip: `captions`, come oggi.
- Altra lingua di un clip: `caption_tracks`. Se la lingua ha un audio suo, o i sottotitoli sono già
  fra i suoi file (`languages[].media`), restano lì, e il menu dei sottotitoli li offre comunque.
  Unica eccezione: sottotitoli fatti per un audio proprio della lingua, mentre Immagini e media è
  spento. I tempi non andrebbero bene, quindi non si offrono e la finestra lo dice.
- Slide: due campi nuovi, `Slide.captions` e `Slide.caption_tracks`, con la stessa forma di un clip.

**Nel lettore.**
- I sottotitoli della slide seguono l'orologio della timeline base: si fermano in pausa, si spostano
  con la barra. Aspetto, pulsante CC, tasto C e scelta della lingua sono gli stessi dei clip.
- Mentre un clip con sottotitoli suona o è in pausa, si vedono solo i suoi, anche nei silenzi: quelli
  della slide non compaiono a tratti fra una frase e l'altra. Tornano quando il clip finisce o si
  ferma. Mai due insieme. L'esportazione video segue la stessa regola.
- Con una finestra video aperta i sottotitoli della slide non si vedono.
- CC compare anche quando li ha solo la slide. Restano spenti finché lo studente non li accende.
- Un sottotitolo oltre la fine della slide è segnalato dal controllo del corso.
- L'esportazione video li scrive nel `.srt` o nell'immagine, come quelli dei clip.

## Parte 3. Player per lingua

Nella finestra Player in alto si sceglie la lingua, o se ne aggiunge una. Per una lingua diversa
dalla principale ogni voce mostra il valore principale; quando è cambiata ha un segno e una freccia
per tornare alla principale. Una modifica alla principale arriva a tutte le lingue che non l'hanno
cambiata. L'anteprima mostra la lingua scelta. **Applica** resta un solo passo di annullamento per
tutte le lingue toccate.

| Diverso per lingua | Uguale per tutte |
|---|---|
| Logo, copertina, immagine intorno alla slide, audio di fondo | Navigazione, accesso dal menu, sblocco di Avanti |
| Colori, tema chiaro o scuro, font, angoli | Barra di avanzamento: cosa permette |
| Disposizione; volume, velocità, schermo intero, trascrizione, titolo visibili o no | Completamento, quiz, punteggi, tentativi |
| Pulsanti propri, menu proprio, risorse, glossario | Barra, Avanti e Indietro, pulsante del menu: presenti o no; ripresa, tasti, gesti |
| Etichette, stile dei sottotitoli | Dimensione del player e vista a colonna sul telefono |

Motivo della seconda colonna: lo studente può cambiare lingua a metà, e il corso deve valere lo
stesso (`triggers.md`, "Several languages"). Per lo stesso motivo:

- In un menu proprio di una lingua cambiano voci, ordine e testi. Se una slide è bloccata lo decide
  sempre il menu principale, e `Menu.TotalSlides` e `Menu.Progress` si contano su quello.
- I pulsanti propri di una lingua sono liberi, azioni comprese. Se un'azione che completa il corso,
  lo riavvia o cambia una variabile c'è solo in alcune lingue, il controllo del corso avvisa.

- Copertina e audio di fondo oggi sono in Course Info › Cover and sound: restano lì, con la stessa
  scelta della lingua.
- **Elenchi** (pulsanti, menu, risorse, glossario): finché la lingua segue la principale, si
  traducono i testi come oggi. **Personalizza per questa lingua** ne fa una copia già tradotta e
  indipendente, i cui testi non compaiono più fra quelli da tradurre. Tornare alla principale chiede
  conferma e ripristina le traduzioni di prima.
- Le impostazioni della singola slide ("Player on this slide") restano uguali per tutte e vincono su
  quelle del corso, come oggi.
- **Dati:** le differenze stanno nella lingua (`languages[]`) e si applicano dove la lingua diventa
  un corso normale (`course_in_language`). Di nuovo il lettore impara solo la lingua delle slide distinta da quella del
  player.
- Vale anche per i pacchetti di una lingua sola. I file usati da una lingua entrano nel pacchetto
  solo se quella lingua c'è.

## Ordine

Tre consegne, ognuna usabile da sola: Traduzioni e globo, Sottotitoli, Player per lingua.

## Come si capisce che funziona

- Da corso vuoto: aggiungere una lingua, tradurre un titolo e vederlo sulla slide senza aprire File.
- Aggiungere una lingua per i soli sottotitoli e player: nessun avviso sulle slide, e nel corso
  pubblicato player e sottotitoli cambiano lingua mentre le slide restano nella principale.
- Dare sottotitoli in due lingue a una slide senza audio e a un audio, e vederli nel corso
  pubblicato, anche dopo un cambio di lingua.
- Cambiare il logo per una lingua, poi un colore nella principale: la lingua ha il suo logo e il
  colore nuovo.
- Un corso con sottotitoli salvati in entrambi i modi di oggi si apre, si modifica e suona uguale.
- Tastiera, lettore di schermo, finestra 1366×768 e lingue da destra a sinistra funzionano.

## Lasciato a chi sviluppa

Nomi dei comandi e dei campi; come ricordare il testo principale di una riga tradotta; come
dividere le note in righe; widget della tabella; testo degli avvisi; limiti di numero e dimensione.

## Scelte fatte senza chiedere

Dopo il controllo di un revisore: che cosa contiene ogni casella; due lingue distinte per player e
slide; i sottotitoli del clip coprono anche i suoi silenzi; blocchi e conteggi sempre dal menu
principale; pulsanti liberi con avviso; barra, Avanti, Indietro e menu presenti o assenti per tutte
le lingue; nessun pacchetto separato per una lingua con i soli Sottotitoli.

## Fuori da questo documento

Il numero di versione del formato: anche questi campi nuovi sarebbero rifiutati dalla 0.21.0. È la
decisione già aperta e riguarda tutto il ramo.

## Richieste arrivate durante lo sviluppo (da progettare)

- **Tradurre tutto dalla slide.** Con il globo su un'altra lingua, l'autore cambia testi e media
  direttamente sulla slide e la modifica vale solo per quella lingua. Oggi vale per i testi (doppio
  clic); immagini, audio, video e i campi del pannello Properties cambiano ancora la lingua principale.
- **Layout diverso per lingua.** Posizione e dimensione degli oggetti, visibilità e slide master
  diversi per lingua. Prima era fuori da questo documento; l'utente lo indica come idea avanzata,
  non ancora come lavoro approvato.
