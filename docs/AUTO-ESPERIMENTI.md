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
