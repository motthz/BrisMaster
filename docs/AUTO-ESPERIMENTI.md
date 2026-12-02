# Diario dei cicli automatici di riconoscimento

Ogni ciclo automatico (quattro al giorno, dalla 0.7.0) aggiunge qui una voce: data, tipo di
ciclo, ipotesi, cosa ha provato, risultato misurato e idee per i cicli successivi. I cicli si
alternano: uno di **esplorazione** (scenari e tecniche nuove, anche fuori dalla repo) e uno di
**consolidamento** (l'esperimento più promettente diventa un miglioramento rilasciabile).

## Ciclo 1 — 2026-12-02 00:00 — esplorazione

**Ipotesi.** Lo schermo che arriva compresso (streaming, desktop remoto, siti che servono
immagini JPEG) e lo zoom del browser a valori non interi possono far sbagliare la lettura: il
banco esistente usa solo riduzioni intere (`shrink_by`) e immagini senza perdita.

**Cosa ho provato.** Nuovo banco `banco_compressione_zoom` (`vision/compression_tests.rs`,
ignorato): JPEG vero (crate `image`) a qualità 85, 60, 35, 15; zoom bilineare 80%, 90%, 110%,
125%, 150%; due combinazioni (zoom 80% + JPEG 35, zoom 67% + JPEG 60). Tre tavoli (panno, legno,
carte da 110 px con le scritte del sito), due stili, quattro tavolate da sei carte. Variabili:
`COMPRESSIONE=nome`, `ASPETTO=nome`, `VERBOSO=1`, `SALVA=dir`.

**Risultato.**
- Compressione e zoom da soli non fanno perdere carte: sul panno e sul legno 48/48 giuste in
  tutte le 12 condizioni.
- Il tavolo "carte da 110 px con scritte" sbagliava già **senza degradazioni**: la mia giocata
  era letta sempre come la stessa carta (Nove/Otto di bastoni, margine 1,76 con lo stile 0; incerta
  con lo stile 1). Causa: il riquadro bianco del sito con il "7" grande ha la misura di una carta
  da 110 px, sta più in basso della mia carta giocata e `scene` prendeva come mia la candidata più
  bassa. Il JPEG a 85 o 15 e lo zoom 80-110% a volte lo nascondevano per caso (errore
  intermittente, non un effetto della compressione).
- Correzione (`detect.rs::scene`, interruttore `SENZA_TAVOLA_SICURA`): con tre o più candidate in
  tavola, la mia è la più bassa fra quelle con somiglianza ≥ 0,85; se nessuna, la più bassa.
- Caso nuovo `small_cards_ignore_a_card_sized_number_below_my_play`: 0/8 prima, 8/8 dopo.
- Banco di compressione dopo la correzione: 1728/1728 giuste e sicure (prima 28 sicure sbagliate e
  28 incerte, tutte sul riquadro).
- Test del workspace verdi (Linux); matrice di confronto con la 0.7.0 rifatta in locale: 61 casi
  appaiati, 0 regressioni.
- Registro cicli: aggiornato con lo strumento Artifact (lettura e modifica della pagina), non con
  gli strumenti claude-artifacts, che in questa sessione non ci sono.

**Prossimi cicli.**
- Consolidamento: l'avversario ha lo stesso problema in specchio (un riquadro sopra la sua carta,
  fra i dorsi e il tavolo) — provare un riquadro sopra la carta dell'avversario.
- Esplorazione: mazzi regionali non napoletani (piacentine, siciliane, trevisane) disegnati da
  `synth.rs` con colori e proporzioni diversi; carte in movimento con sfocatura di movimento
  (motion blur orizzontale), che il banco non genera ancora.
- Il banco di compressione può diventare una griglia più fine sulle carte piccole (80-100 px),
  dove il JPEG a 35 cambia gli esiti.

## Ciclo 2 — 2026-12-02 06:00 — correzione PR

PR 98 unita e v0.7.0.1 pubblicata. Banchi su riquadri vicino alle carte giocate, carte da 70-100 px
con JPEG e carta in volo sfocata: nessun errore nuovo, nessuna release. Banchi conservati sul ramo
`esplora/riquadri-volo-sfocato` (dettagli nel registro dei cicli).

## Ciclo 3 — 2026-12-02 12:00 — esplorazione (priorità: carte perse per lag)

**Ipotesi.** Un lag del sito durante una presa (schermo fermo o catture saltate) fa perdere
una carta giocata e l'errore si propaga al resto della partita; serve un banco che lo misuri su
ogni presa e ogni momento, non solo sulle tre prese fisse di `CaptureLoss`.

**Cosa ho provato.** Nuovo banco `banco_lag` (`assistant/lag_tests.rs`, ignorato): partita
sintetica completa, quattro catture da 400 ms per stato; un solo lag per partita sulla presa
1-20, nel momento dell'apertura, della risposta o della risposta più pescata; modo `Frozen` (il
sito non ridisegna, le catture ripetono lo stato prima) o `Skipped` (nessuna cattura); carta
visibile per 1 fotogramma o per nessuno. 200 partite per seme. Variabili: `BRIS_LAG_SEEDS=1,2`,
`BRIS_LAG_ONLY=presa:Momento:visibili:Modo`, `BRIS_LAG_TRACE=1`, `BRIS_LAG_TUTTI=1`. Le letture
di immagini identiche si riusano fra le varianti (`BRIS_LAG_SENZA_CACHE=1` per rifarle): un seme
passa da circa 37 a 5,5 minuti.

**Risultato della misura (0.7.0.1, semi 1 e 2).**
- Carta visibile per un solo fotogramma: 160/160 partite intatte. Il problema vero è la carta
  mai visibile.
- Partite intatte 361/400; giocate giuste 15749/16000; 94 giocate sicure ma sbagliate.
- Caso più dannoso riprodotto: apro io, la risposta avversaria non arriva mai, vinco, pesco e apro
  la presa dopo con la carta pescata. Tre difetti in fila: (1) `glimpsed_opp` proponeva la carta
  della presa dopo come risposta mancante (non aveva il taglio "mia apertura successiva già in
  tavola" che `next_opp_play` ha), e la proposta si accettava da sola; (2) `CatchUpSearch` trovava
  come unica la soluzione "risposta = carta della presa dopo" lasciando sparire la carta che avevo
  pescato e giocato; (3) `resync_with` scartava il caso come "mano invariata" perché la carta
  pescata era già in tavola e non in mano.

**Correzione rilasciata (0.7.0.2).** `my_next_play_seen` comune a `next_opp_play` e
`glimpsed_opp` (interruttore `SENZA_LAG_PRESA_DOPO`); `CatchUpSearch` scarta le ricostruzioni che
lasciano fuori una mia carta vista in mano e poi dalla mia parte del tavolo
(`SENZA_LAG_CARTA_ORFANA`); `resync_with` riconosce "ho vinto, pescato e aperto con la pescata"
e registra la presa con risposta ignota più la mia apertura (`SENZA_LAG_APERTURA_PESCATA`). La
risposta ignota si ricostruisce a fine partita con `repair_missing_reply`.
- Caso nuovo `lag_hides_the_reply_and_i_open_with_the_card_i_drew`: fallisce con i tre
  interruttori (comportamento 0.7.0.1), passa ora.
- Risposta mai vista: 66/80 → 72/80 partite intatte. Banco intero: 361/400 → 367/400, giocate
  giuste 15749 → 15778, sicure sbagliate 94 → 83, nessuna partita peggiorata.

**Prossimi cicli (sempre sul lag).**
- Seme 2, presa 8, risposta mai vista: 18/40 giuste, lo storico slitta ancora (caso diverso:
  da tracciare con `BRIS_LAG_ONLY=8:Reply:0:Frozen BRIS_LAG_SEEDS=2 BRIS_LAG_TRACE=1`).
- `ReplyAndDraw` con catture saltate (risposta e pescata mai viste): 23 partite su 40 rotte, in
  alcune (seme 2, prese 4 e 7) oltre 20 giocate sicure sbagliate: il caso più grave rimasto.
- Presa 19-20 a mazzo finito con risposta mai vista: 2 giocate sbagliate ma storico intatto,
  provare la deduzione dalle carte rimaste prima dell'ultima presa.
- Allargare il banco a più semi e a lag di durata intermedia (2-3 fotogrammi) e fotogrammi fuori
  ordine.
