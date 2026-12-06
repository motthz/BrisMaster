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

## Ciclo 4 — 2026-12-02 18:00 — consolidamento (priorità: carte perse per lag)

**Ipotesi.** Il caso più grave rimasto nel banco dei lag è `ReplyAndDraw` con catture saltate:
la seconda carta della presa e il tavolo vuoto con la pescata non arrivano mai, e la prima
lettura dopo il lag mostra già l'apertura della presa dopo. Senza il tavolo vuoto nessuno dei
tagli "presa dopo" del ciclo 3 scatta (si basano su una carta vista prima in mano).

**Cosa ho provato.** Misura della 0.7.0.2 sul banco (semi 1 e 2): 367/400 partite intatte,
15778/16000 giocate giuste, 83 sicure sbagliate; `ReplyAndDraw:0:Skipped` 23 partite rotte su 40.
Tracciate `1:8` e `1:7` (`BRIS_LAG_ONLY=8:ReplyAndDraw:0:Skipped BRIS_LAG_TRACE=1`). Due casi:
1. Apro io, lag, poi dalla mia parte c'è da sola la carta pescata (mai vista in mano) e la mia
   apertura non c'è più. `opp_sight` conta una carta sola nella mia casella mai vista in mano come
   dell'avversario già dopo una lettura (`SENZA_SOLA_MAI_IN_MANO`): diventava la risposta, sicura.
   Correzione: `my_drawn_lead_seen` (interruttore `SENZA_LAG_PESCATA_MAI_VISTA`) dà la lettura da
   cui si gioca la presa dopo; `next_opp_play` e `glimpsed_opp` tagliano le carte viste da lì in
   poi, e `advance` riparte con `resync_from(scene, true)`, che già sa registrare "ho vinto, pescato
   e aperto con la pescata" con la risposta ignota (ricostruita a fine partita).
2. Apre l'avversario, lag, poi la sua carta non c'è più, in mano c'è la pescata e dalla mia parte
   c'è un'altra mia carta. `next_my_play` la prendeva come risposta e la risposta vera finiva nella
   presa dopo (due giocate scambiate). Correzione: `reply_hidden_by_lag` (interruttore
   `SENZA_LAG_RISPOSTA_MIA`): con la lettura sicura della mano di adesso, due carte mancanti, una
   pescata nuova, una delle due mancanti in tavola da sola dalla mia parte comparsa dopo la sparizione
   dell'apertura avversaria e l'altra mai vista in tavola, la risposta è l'altra.

**Risultato.**
- Casi nuovi `lag_hides_reply_and_draw_and_i_open_with_a_card_never_seen_in_hand` (1:8) e
  `lag_hides_my_reply_and_draw_and_i_open_with_another_card` (1:7): falliscono con gli interruttori
  (comportamento 0.7.0.2), passano ora.
- `ReplyAndDraw:0:Skipped`: storico giusto 17/40 → 25/40 (42,5% → 62,5%), giocate giuste
  1446/1600 → 1475/1600.
- Banco intero: storico giusto 367/400 → 375/400 (91,75% → 93,75%); partite intatte anche nel
  consiglio 367 → 370; giocate giuste 15778 → 15807 (98,61% → 98,79%); sicure sbagliate 83 → 75.
  Otto partite migliorano, nessuna peggiora. Cinque delle partite corrette restano "non intatte"
  solo per un turno di consiglio vecchio, quello che cade dentro il lag (l'app non ha ricevuto
  catture e non può saperlo).

**Prossimi cicli (sempre sul lag).**
- `ReplyAndDraw:0:Skipped` con l'avversario che vince e apre la presa dopo (seme 1, prese 4, 9, 11,
  17): 36/40 giocate, 4 mancanti, carte uscite sbagliate. Si vede la sua apertura e in mano una
  carta nuova: va registrata la presa con la risposta ignota e la sua apertura.
- Seme 2, presa 8 (`Reply` e `ReplyAndDraw`, entrambi i modi): 18/40 giuste, 7 sicure sbagliate:
  resta il caso con più danno per singola partita.
- Turno di consiglio vecchio dentro un lag di catture saltate: valutare un avviso quando fra due
  catture passa più di un secondo (il consiglio si mette in pausa finché lo schermo non torna).
- Allargare il banco a più semi e a lag di 2-3 fotogrammi e fotogrammi fuori ordine.

## Ciclo 5 — 2026-12-03 00:00 — consolidamento (priorità: carte perse per lag)

**Richiesta puntuale di Motthz (2 dicembre, 23:10).** Nella Briscola il consiglio usa sempre e
solo la precisione Massima: tolto il menu Veloce/Normale/Massima, `app::briscola_samples` porta a
`ISMCTS_FROM` ogni valore salvato più basso (al caricamento delle impostazioni e in `side_ui`,
quindi anche nella finestra compatta). `engine_cfg` non cambia (i test e il controllo
"regressione" lo usano con pochi mondi). Caso nuovo `saved_fast_or_normal_precision_still_runs_massima`.

**Ipotesi.** Il caso indicato dal ciclo 4: `ReplyAndDraw:0:Skipped` con l'avversario che vince
e apre la presa dopo (seme 1, prese 4, 9, 11, 17). Tracciato `1:4`: apro con 19, la risposta 28
e il tavolo vuoto con la pescata non arrivano mai; poi si vede l'apertura avversaria 17 e in
mano la pescata 37. `next_opp_play` scarta giustamente il 17 (comparso dopo la pescata), ma il
ramo "carta avversaria non vista" chiedeva all'utente di scriverla e restava fermo finché
`stuck >= RESTART`: intanto la presa 5 si giocava e la ripresa perdeva quattro giocate.

**Cosa ho fatto.** `opp_lead_after_lag_seen` (interruttore `SENZA_LAG_APERTURA_AVVERSARIA`): ho
aperto io, la mia carta è sparita dal tavolo da almeno due letture senza tornare in mano, in
mano c'è una carta nuova comparsa dopo, e dalla parte dell'avversario c'è, con sicurezza e
comparsa dopo, una carta che può avere. In quel caso `advance` riparte subito con
`resync_from(scene, true)` (presa con risposta ignota, apertura avversaria nella presa dopo,
ricostruzione a fine partita); se la ripresa non è ancora stabile si torna al percorso di prima.

**Risultato.**
- Caso nuovo `lag_hides_reply_and_draw_and_the_opponent_opens_the_next_trick` (1:4): fallisce
  con l'interruttore (36/40), passa ora (40/40, partita intatta).
- `ReplyAndDraw:0:Skipped`: storico giusto 25/40 → 30/40 (62,5% → 75,0%), giocate giuste
  1475/1600 → 1495/1600.
- Banco intero: storico giusto 375/400 → 380/400 (93,75% → 95,0%); intatte anche nel consiglio
  370 → 375; giocate giuste 15807 → 15827 (98,79% → 98,92%); sicure sbagliate 75 → 74. Sei
  partite migliorano (1:4, 1:11, 2:1, 2:3, 2:5 intatte; 1:9 da 36 a 37), nessuna peggiora.

**Prossimi cicli (sempre sul lag).**
- Seme 1, presa 9 `ReplyAndDraw:0:Skipped`: migliora ma resta a 37/40, da tracciare
  (`BRIS_LAG_ONLY=9:ReplyAndDraw:0:Skipped BRIS_LAG_SEEDS=1 BRIS_LAG_TRACE=1`).
- Seme 2, presa 19 (`Reply` e `ReplyAndDraw`, entrambi i modi): 38/40 con una giocata sicura ma
  sbagliata e punti sbagliati, a mazzo finito: provare la deduzione dalle carte rimaste.
- Seme 2, presa 8: resta il caso con più danno per singola partita.
- Il prossimo ciclo dovrebbe essere di esplorazione: allargare il banco a più semi, lag di 2-3
  fotogrammi e fotogrammi fuori ordine, per vedere se le correzioni reggono su partite diverse.

## Ciclo 6 — 2026-12-03 06:00 — esplorazione (priorità: carte perse per lag)

**Ipotesi.** Il banco dei lag girava solo sui semi 1 e 2: allargarlo a più partite per vedere se
le correzioni reggono e trovare il caso che fa più danno. Il seme 2, presa 8 (18/40 giocate
giuste, 7 sicure ma sbagliate, in tutte e tre le varianti) restava il peggiore per singola partita.

**Cosa ho provato.** Misura della 0.7.0.4 sui semi 1-4 (800 partite): intatte 752/800, giocate
giuste 31781/32000, sicure sbagliate 82. Tracciato `2:8:Reply:0:Frozen` con un'aggiunta temporanea
che stampava i punteggi della mano: apre l'avversario (1), la mia risposta 38 (cavallo di bastoni)
non si vede mai, poi in mano c'è la pescata 32 (tre di bastoni) nello stesso posto. La lettura
dava 32 con somiglianza 0,99 contro 0,24, ma `smooth` (il ritocco "mentre non si pesca la mano ha
solo carte mie: una carta nuova dello stesso seme di una mia carta non vista, nello stesso posto e
mai vista in tavola, è quella letta male") alzava il 38 sopra il 32 di 1,0. Così `full_hands` non
registrava la mano nuova, `played_from_hand` non scattava (e comunque `misread_of` diceva "letta
male"), la presa restava aperta e dopo `STALL` letture la partita si ricostruiva male.

**Correzione.** Interruttore `SENZA_LAG_RISPOSTA_SOMIGLIANTE`: (1) in `smooth` il ritocco non si
applica se c'è una presa in corso la cui carta, già vista in tavola, non si vede più da nessuna
parte e dalla mia parte del tavolo non c'è niente (presa chiusa, mazzo con almeno due carte);
(2) `played_from_hand` non si ferma su `misread_of` quando `lead_closed_by_reply` dice che apriva
l'avversario, la sua carta è sparita, dalla mia parte non c'è niente e la carta sparita dalla
mano era stata vista almeno tre volte con sicurezza.

**Risultato.**
- Caso nuovo `lag_hides_my_reply_and_the_draw_looks_like_the_card_i_played` (seme 2, presa 8,
  `Reply` fermo e saltato, `ReplyAndDraw` saltato): fallisce con l'interruttore (18/40), passa ora.
- Semi 1-4: intatte 752/800 → 763/800 (94,0% → 95,4%); giocate giuste 31781 → 31883 su 32000
  (99,32% → 99,63%); sicure sbagliate 82 → 59. Diventano intatte 2:8 (tre varianti), 2:16 (due),
  3:1 (tre), 4:6 (tre); 2:16 `ReplyAndDraw` passa da 32 a 37. Nessuna partita peggiora.
- Semi 1-2 (il banco delle release precedenti): intatte 375 → 380 su 400; giocate giuste
  15827 → 15914; sicure sbagliate 74 → 53.

**Prossimi cicli (sempre sul lag).**
- Seme 2, prese 4 e 7, `ReplyAndDraw:0:Skipped`: 8/40 e 13/40 giocate giuste con 26 e 21 sicure
  sbagliate e solo 17 prese: ora sono il caso più dannoso del banco. Da tracciare con
  `BRIS_LAG_ONLY=4:ReplyAndDraw:0:Skipped BRIS_LAG_SEEDS=2 BRIS_LAG_TRACE=1 DEBUG_PASSI=1`.
- Lo stesso ritocco di `smooth` può colpire anche fuori dal lag quando la presa si chiude in un
  attimo: provare il banco con prese chiuse in un solo fotogramma.
- Seme 1, presa 1 `Lead:0`: 40/40 giocate ma punti sbagliati e 16 turni di consiglio sbagliati
  (chi apre la partita dedotto male?).
- Presa 18-19 a mazzo finito (tutti i semi): 2-3 giocate sbagliate, spesso una sicura.

## Ciclo 7 — 2026-12-03 12:00 — consolidamento (priorità: carte perse per lag)

**Ipotesi.** I due casi più dannosi indicati dal ciclo 6: seme 2, prese 4 e 7,
`ReplyAndDraw:0:Skipped` (8/40 e 13/40 giocate giuste, 26 e 21 sicure ma sbagliate). In entrambi
apre l'avversario e il lag nasconde la mia risposta e la pescata.

**Cosa ho provato.** Misura della 0.7.0.5 sui semi 1-4: 763/800 intatte, 31883/32000 giocate
giuste, 59 sicure sbagliate (uguale al ciclo 6). Tracciati i due casi con `BRIS_LAG_TRACE=1
DEBUG_PASSI=1` (e un'aggiunta temporanea che stampava mano, tavolo e i rilevatori a ogni passo):
1. Presa 4: vinco io, pesco 26 e apro subito la presa 5 con 26. Allo schermo di dopo: l'apertura
   avversaria è sparita, dalla mano manca solo la risposta (10, mai vista in tavola) e dalla mia
   parte c'è 26, mai vista in mano. Nessun rilevatore copriva il caso (`reply_hidden_by_lag` vuole
   due carte mancanti e una pescata in mano): l'app restava in `MyMove`, poi ripartiva dallo
   storico perdendo una presa. Correzione: `reply_before_drawn_lead` (interruttore
   `SENZA_LAG_RISPOSTA_E_PESCATA_GIOCATA`), chiamato da `next_my_play`: lettura sicura della mano
   di adesso uguale alla mano meno una carta, quella carta vista in mano almeno tre volte e mai in
   tavola, con quella carta la presa è mia (`cards::beats`), e dalla mia parte c'è, sicura e
   comparsa dopo la sparizione dell'apertura, una carta mai vista in mano. La risposta è la carta
   mancante; poi la ripresa già esistente registra pescata e apertura.
2. Presa 7: vince l'avversario, pesco 38 (cavallo di bastoni) al posto della risposta 31 (due di
   bastoni) e lui apre la presa 8. `check_hand` vedeva una carta nuova sicura e una mancante mai
   vista in tavola e "correggeva" la pescata 31 → 38: la risposta diventava 38 e tutto slittava.
   La guardia "presa chiusa" di `check_hand` valeva solo con il tavolo vuoto. Correzione
   (interruttore `SENZA_LAG_APERTURA_DOPO_RISPOSTA`): apriva l'avversario, la sua carta vista in
   tavola non c'è più, dalla mia parte non c'è niente e dalla sua c'è una carta sicura diversa,
   non mia e non uscita: la presa è chiusa, la mano non si corregge. Poi `played_from_hand` trova
   la risposta come già faceva dal ciclo 6.

**Risultato.**
- Casi nuovi `lag_hides_my_reply_and_draw_and_i_open_with_the_card_i_drew` (2:4) e
  `lag_hides_my_reply_and_draw_and_the_opponent_opens_with_a_new_card` (2:7): falliscono con gli
  interruttori (8/40 e 13/40), passano ora (40/40, punti e carte uscite giusti; 2:4 tiene un solo
  turno di consiglio vecchio, quello dentro il lag).
- Semi 1-4: giocate giuste 31883 → 31945 su 32000 (99,63% → 99,83%); sicure sbagliate 59 → 12;
  intatte 763 → 765 su 800 (95,4% → 95,6%). Migliorano 2:4, 2:7 e anche 2:16 `ReplyAndDraw`
  (37/40 → intatta). Nessuna partita peggiora.

**Prossimi cicli (sempre sul lag).**
- Restano 35 partite non intatte su 800, quasi tutte con 37-39 giocate giuste: le più frequenti
  sono a mazzo finito (prese 18-20) e il seme 1 presa 9 `ReplyAndDraw` (37/40). Prossimo
  consolidamento: deduzione dalle carte rimaste a mazzo finito.
- Turno di consiglio vecchio dentro un lag di catture saltate (2:4 e altri): avviso o pausa del
  consiglio quando fra due catture passa più di un secondo.
- Esplorazione: lag di 2-3 prese consecutive e fotogrammi fuori ordine, che il banco non copre.

## Ciclo 8 — 2026-12-03 18:00 — esplorazione (partite di fila: rivincita e abbandono)

**Perché questo tema.** Gli ultimi cinque cicli erano tutti sul lag; la priorità attuale chiede di
alternare. Nessun banco misurava cosa succede quando sul sito si gioca una partita dopo l'altra
senza toccare l'app, che è il modo normale di giocare.

**Banco nuovo.** `banco_rivincita` (`assistant/rematch_tests.rs`, ignorato): partita A finita del
tutto (con o senza schermo vuoto dopo), abbandonata dopo ogni presa 0-19 o con l'apertura della
presa 1-20 in tavola, poi partita B completa; ogni stato resta quattro catture da 400 ms, quindi
il tavolo vuoto della distribuzione nuova dura 1,6 s se apre l'avversario. Si misura solo la B
(giocate, punti, carte uscite, consiglio). Variabili `BRIS_RIVINCITA_SEEDS`, `BRIS_RIVINCITA_ONLY`,
`BRIS_RIVINCITA_TRACE`, `BRIS_RIVINCITA_TUTTI`.

**Misura della 0.7.0.6 (semi 1-4, 168 coppie).** Partite B intatte 16/168 (9,5%), giocate giuste
925/6720 (13,8%), 1400 sicure ma sbagliate. Le partite finite del tutto vanno bene (il passo
`Over` fa ripartire subito); quasi tutte le partite abbandonate rovinano la B per intero.

**Cause trovate (tracciato `BRIS_RIVINCITA_TRACE=1`).**
1. `new_deal` chiede sei scatti (circa 2,1 s) di letture uguali con il tavolo vuoto: se
   l'avversario apre prima, il contatore si azzera e la partita nuova non si riconosce più. Resta
   solo `check_mismatch`, che dice "premi Nuova partita".
2. La briscola nuova letta con margine 2,79 (sicura, ma sotto il "molto sicura" 2,8 che serve a
   `other_trump`) non contava come briscola diversa.
3. Se la mano nuova contiene la briscola della partita vecchia, `fix_layout` la considera una carta
   impossibile in mano (briscola ancora sotto il mazzo) e butta tutta la lettura tenendo solo la
   "briscola": la mano nuova non si vede mai.
4. Se la mano nuova ha una carta in comune con la mano vecchia (circa una volta su cinque),
   `new_hand` è falso.

**Correzione (interruttore `SENZA_RIVINCITA_RAPIDA`).** `looks_like_new_deal`: tavolo vuoto,
briscola letta con sicurezza e diversa da quella della partita, tre carte in mano sicure, diverse
fra loro e dalla briscola, almeno due non mie (fra due tavoli vuoti di una stessa partita la mano
cambia di una sola carta). Allora `new_deal` ricomincia dopo due scatti invece di sei, e
`fix_layout` non scarta la lettura per la briscola vecchia in mano.

**Risultato.**
- Casi nuovi `abandoned_game_then_new_deal_starts_a_new_game` (seme 1, abbandono dopo la presa 1
  e con l'apertura della presa 5 in tavola): falliscono con l'interruttore, passano ora.
  `finished_game_then_rematch_stays_intact` fissa il caso che andava già.
- Semi 1-4: partite B intatte 16/168 → 166/168 (9,5% → 98,8%); giocate giuste 925 → 6677 su
  6720 (13,8% → 99,4%); sicure sbagliate 1400 → 23. Nessuna partita peggiora.
- Test del workspace verdi su Linux (179 + gli altri crate).

**Prossimi cicli (temi vari).**
- Rivincita, casi rimasti: seme 3 `MidTrick(19)` (abbandono a mazzo finito con un'apertura in
  tavola: 0/40) e seme 4 `AfterTrick(0)` (abbandono prima della prima giocata: 37/40, tre giocate
  sbagliate). Allargare il banco: distribuzione nuova vista per una o due catture sole, schermata
  di fine partita con le carte ancora in tavola, finestra coperta durante il cambio.
- Lag (non prima del prossimo ciclo): lag a mazzo finito (prese 18-20) e seme 1 presa 9.
- Falsi positivi: elementi del sito presi per carte durante l'animazione della distribuzione.

## Ciclo 9 — 2026-12-04 00:00 — esplorazione (finestra coperta o ridimensionata)

**Perché questo tema.** Il ciclo 8 era sulle rivincite, i cicli 3-7 sul lag. Nessun banco misurava
la cosa più comune che fa chi gioca: passare a un'altra finestra mentre l'avversario pensa, o
rimpicciolire/ingrandire il browser a metà partita. Per qualche secondo l'app non vede il tavolo.

**Banco nuovo.** `banco_finestra` (`assistant/window_tests.rs`, ignorato): partita completa in cui,
dall'inizio della presa 2, 5, 9, 13 o 17, il tavolo è coperto da un'altra finestra (grigia con
testo) per 1, 2, 3, 5 o 6 stati (ogni presa sono tre stati: apertura, risposta, pescata; 3 = una
presa intera, 6 = due), oppure lo schermo catturato si scala di 0,6, 0,75 o 1,3, oppure è coperto
per una presa e torna scalato. Si misurano le giocate viste (almeno una cattura) registrate giuste,
le sicure sbagliate, e il consiglio dalla presa dopo il ritorno. Variabili `BRIS_FINESTRA_SEEDS`,
`BRIS_FINESTRA_ONLY`, `BRIS_FINESTRA_TRACE`, `BRIS_FINESTRA_TUTTI`. Gira in circa 12 minuti.

**Misura della 0.7.0.7 (semi 1-4, 220 partite).** Seguite 99/220 (45,0%), giocate viste giuste
6940/8480 (81,8%), 680 sicure sbagliate, consiglio sbagliato dopo il ritorno 300/2176. La finestra
solo ridimensionata va bene (la misura delle carte si riprende alla prima lettura). Le coperture di
una presa intera (3 stati) rovinano quasi sempre la partita.

**Causa (tracciato `BRIS_FINESTRA_TRACE=1`, seme 1 `Covered(5, 3)`).** L'app era in `Draw(1)` (la
presa 4 chiusa, la pescata ancora da vedere). Torna il tavolo vuoto con la mano [25, 37, 20]: il 5
è stato giocato nella presa nascosta, 37 e 20 sono nuove. `next_draw` prendeva il 20 come pescata,
poi la presa nascosta non si contava: l'apertura avversaria della presa 6 diventava della presa 5
e lo storico restava spostato fino a una ripresa tre prese dopo. Inoltre `resync_with` e
`restart_empty`, chiamati in `Draw`, contavano la pescata attesa come una presa in più.

**Correzione (interruttore `SENZA_FINESTRA_PRESA_NASCOSTA`).** `hidden_trick_while_drawing`: dopo
un tratto senza tavolo (`vision.gap`), in `Draw` la mano letta tutta con sicurezza ha almeno una
mia carta in meno e più carte nuove di quelle da pescare: la pescata non si prende, si chiama
`resync_with(scene, true, false)` (presa nascosta con la carta avversaria ignota; a tavolo vuoto
`restart_empty`, poi la prima carta in tavola dice chi apre). In `resync_with` e `restart_empty` la
pescata attesa (`pos.to_draw`) non conta più come presa fatta.

**Risultato.**
- Caso nuovo `covered_window_for_a_whole_trick_keeps_following_the_game` (seme 1 `Covered(5, 3)`,
  seme 3 `Covered(9, 3)`, seme 4 `CoveredResized(5, 3, 0.75)`): fallisce con l'interruttore, passa ora.
- Banco finestra: seguite 99 → 166 su 220 (45,0% → 75,5%); giocate viste giuste 6940 → 7681 su
  8480 (81,8% → 90,6%); sicure sbagliate 680 → 344; consiglio sbagliato dopo il ritorno 300 → 163
  su 2176 (13,8% → 7,5%). Nessuna partita seguita prima smette di esserlo; 16 partite già rovinate
  perdono una giocata vista giusta o ne aggiungono una sicura sbagliata (coperture di due prese:
  vedi sotto).
- Test del workspace verdi su Linux (180 + gli altri crate); banchi dei lag e delle rivincite: vedi
  il corpo della PR.

**Prossimi cicli (temi vari).**
- Finestra coperta per due prese intere (`Covered(k, 5)` e `Covered(k, 6)`, 39 delle 54 partite
  rimaste): dalla mano (una carta in meno, due nuove) non si capisce se le prese nascoste sono una
  o due (pescata e giocata subito). Idee: contare le prese quando il mazzo finisce (oggi si corregge
  solo il totale) e rinumerare le prese dopo il buco; usare il tempo passato al buio come indizio
  debole; chiedere conferma all'utente solo in quel caso.
- Seme 3 `CoveredResized(*, 3, *)`: partita seguita ma 19 prese alla fine (l'ultima presa non si
  chiude dopo una finestra tornata a un'altra grandezza).
- Lag (tocca di nuovo dal prossimo ciclo): mazzo finito, prese 18-20, e seme 1 presa 9.
- Rivincita: abbandono a mazzo finito con un'apertura in tavola (seme 3 `MidTrick(19)`).

## Ciclo 10 — 2026-12-04 06:00 — consolidamento (lag: prima presa vista tutta insieme)

**Perché questo tema.** Il ciclo 9 era un'esplorazione sulla finestra coperta, il ciclo 8 sulle
rivincite: tocca di nuovo al lag (uno solo di fila). Nel banco dei lag rimisurato sulla 0.7.0.8 il
caso più dannoso non era a mazzo finito ma all'inizio: seme 1 `1:Lead:0` (schermo fermo e catture
saltate), 40/40 giocate giuste ma punti sbagliati e **16 turni su 20 con il consiglio calcolato su
una posizione sbagliata**. È la partita intera rovinata per chi gioca, senza che nessuna giocata
risulti sbagliata. Succede anche, fuori dal banco, quando l'app comincia a guardare un attimo dopo
la prima carta.

**Misura della 0.7.0.8.** Banco dei lag semi 1-4: 765/800 intatte (95,6%), 31945/32000 giocate
giuste. Banco nuovo `banco_prima_presa` (`assistant/first_trick_tests.rs`, ignorato; variabili
`BRIS_PRIMA_SEEDS=1-40`, `BRIS_PRIMA_TUTTI`): apertura della prima presa mai vista nei semi 1-40,
schermo fermo e catture saltate, 80 partite. Intatte 68/80 (85,0%), punti giusti 68/80, giocate
giuste 3200/3200, turni con consiglio sbagliato 188/1600 (11,8%). Le 12 partite rovinate (semi 1,
5, 9, 27, 33, 39) hanno tutte 15-16 turni di consiglio sbagliato.

**Causa (`DEBUG_PASSI=1`, `BRIS_LAG_TRACE=1`).** La prima lettura del tavolo ha apertura e risposta
insieme, con in mano due carte: `first_player` decide "ho aperto io" (`hand_at_first_play ==
Some(2)`), ma con le due carte comparse nello stesso fotogramma non c'è nessuna prova. Se apriva
l'avversario e l'ordine cambia il vincitore, l'app mi dà la presa; alla presa 2 apre lui, l'app
resta in `MyMove`, aspetta anche la mia carta e registra la presa 2 al contrario: le giocate tornano
(si contano per presa e giocatore), i punti no, e lo sbaglio si trascina finché per caso il
vincitore torna giusto.

**Correzione (interruttore `SENZA_PRIMA_PRESA_RIORDINATA`).** In `advance_inner`, dopo una sola
presa e con il tavolo vuoto, se si vede aprire con sicurezza il giocatore che secondo l'app non ha
vinto la prima presa (`next_opp_play` / `next_my_play` con il turno invertito), si chiama
`reorder_first_trick`: solo se le due carte della prima presa sono comparse in tavola nello stesso
fotogramma, chi apre non l'ha detto l'utente, con l'ordine invertito la prima presa la vince chi
apre adesso e la cronologia dalla scelta di chi apre è continua. Allora si rigioca la partita da lì
(come `correct_event`) con chi apre invertito e le due giocate della prima presa scambiate; se la
posizione che ne esce non torna (mano, carte uscite, turno) non cambia niente.

**Risultato.**
- Caso nuovo `first_trick_seen_all_at_once_is_reordered_when_the_opponent_leads_next` (seme 1,
  schermo fermo e catture saltate): fallisce con l'interruttore (16 turni di consiglio sbagliato,
  punti sbagliati), passa ora.
- Banco prima presa: intatte 68 → 80 su 80 (85,0% → 100%); turni con consiglio sbagliato 188 → 0
  su 1600 (11,8% → 0%).
- Banco dei lag semi 1-4: intatte 765 → 767 su 800 (95,6% → 95,9%); cambiano solo i due casi
  `1:Lead:0` del seme 1, nessun'altra riga del banco cambia.
- Test del workspace verdi su Linux (181 + gli altri crate).

**Prossimi cicli (temi vari).**
- Lag a mazzo finito (non prima di un ciclo su un altro tema): seme 1 prese 17-19 (`ReplyAndDraw`
  36-38/40, `19:Reply` con due giocate scambiate), seme 1 presa 9 e seme 3 presa 13
  (`ReplyAndDraw`, 37/40), seme 4 `1:ReplyAndDraw` (37/40).
- Inizio partita visto tardi davvero: banco con l'app che parte a partita già cominciata (prima
  lettura con la prima presa in tavola, o a presa 2-3), senza la lettura della mano prima.
- Finestra coperta per due prese intere (vedi ciclo 9) e rivincita con abbandono a mazzo finito.
- Falsi positivi: elementi del sito presi per carte durante l'animazione della distribuzione.

## Ciclo 11 — 2026-12-04 12:00 — esplorazione (app avviata a partita già cominciata)

**Perché questo tema.** Il ciclo 10 era sul lag, il 9 sulla finestra coperta, l'8 sulle rivincite.
Il ciclo 10 proponeva l'inizio partita visto tardi davvero: è una delle cose più comuni per chi
gioca (si apre BrisMaster, o si preme Avvia, quando la partita sul sito è già partita) e nessun
banco la misurava.

**Banco nuovo.** `banco_avvio` (`assistant/late_start_tests.rs`, ignorato): partita completa in cui
l'app riceve la prima cattura solo dalla presa 2, 4, 7, 10, 13, 16 o 18, con il tavolo vuoto
(`Empty`), con l'apertura in tavola (`Lead`) o con le due carte in tavola (`Both`); prima nessuna
cattura. Si misurano le giocate viste registrate giuste (con il numero di presa vero), le sicure
sbagliate, le partite che arrivano a 20 prese e il consiglio dalla presa dopo l'avvio, separando i
turni a mazzo finito (prese 18-20: lì la partita si può sapere, prima no). Variabili
`BRIS_AVVIO_SEEDS` (default 1-4, anche `1-8`), `BRIS_AVVIO_ONLY=Lead(7)`, `BRIS_AVVIO_TRACE`,
`BRIS_AVVIO_TUTTI`. Semi 1-8: circa 4 minuti.

**Misura della 0.7.0.9 (semi 1-8, 168 partite).** Seguite 0/168, giocate viste giuste 36/3640
(1,0%), 2697 sicure sbagliate, arrivate a 20 prese 9/168.

**Cause (tracciato `BRIS_AVVIO_TRACE=1`, `DEBUG_PASSI=1`).**
1. Senza la distribuzione l'app non può sapere a che presa è: crede di essere alla presa 1 e segue
   bene le giocate, ma tutte con il numero di presa spostato (da qui le "sicure sbagliate": carta
   giusta, presa sbagliata).
2. Quando il mazzo finisce davvero l'app lo crede ancora pieno e aspetta una pescata: se l'ultima
   pescata è la briscola e tocca a me, la briscola in mano è "impossibile" (`fix_layout` scarta la
   lettura, `allowed` la esclude) e l'app resta in `Draw(1)` fino alla fine; se la briscola tocca
   all'avversario, alla presa dopo non arriva nessuna pescata e l'app resta in `Draw(1)`; se
   l'avversario gioca la briscola, `fix_layout` la sposta "sotto il mazzo" e la giocata non si vede.
   Le ultime tre prese si perdevano sempre.

**Correzione (interruttori `SENZA_MAZZO_FINITO_PRIMA`, `SENZA_MAZZO_FINITO_BRISCOLA_AVVERSARIO`).**
`deck_end_seen` guarda la lettura grezza (prima di `fix_layout`), con tutte le carte sicure e la
briscola non più sotto il mazzo, mentre la partita crede il mazzo pieno (`deck_len >= 2`, briscola
di nessuno) o aspetta la mia ultima pescata:
- in `Draw(1)` ho in mano la briscola e le due carte che la partita mi dà → prese fatte 17,
  briscola a me;
- in `Draw(1)` la presa dopo è cominciata senza pescata (carta dell'avversario in tavola e mano
  uguale, o mia carta in tavola e mano con una carta in meno) → prese fatte 20 meno le mie carte,
  briscola all'avversario;
- in `OppMove` l'avversario ha in tavola la briscola → prese fatte 20 meno le mie carte all'inizio
  della presa, briscola all'avversario (la sua giocata si registra subito).
Dopo tre letture di fila `deck_ended_early` salva la posizione per Annulla, mette mazzo a zero,
briscola a chi l'ha presa, carte dell'avversario giuste e le prese mancanti come non viste (il
consiglio lo sa da `has_unobserved_played_cards`); se non ci sono altri buchi le prese mancanti
sono le prime e le giocate registrate si rinumerano.

**Risultato.**
- Caso nuovo `late_start_follows_the_game_when_the_deck_runs_out` (seme 1 `Empty(7)` briscola a
  me, seme 2 `Empty(7)` briscola all'avversario, seme 6 `Empty(7)` l'avversario gioca la briscola,
  seme 2 `Lead(2)` la partita aspettava l'ultima pescata): fallisce con l'interruttore, passa ora.
- Banco avvio semi 1-8: giocate viste giuste 36 → 3485 su 3640 (1,0% → 95,7%); sicure sbagliate
  2697 → 0; arrivate a 20 prese 9 → 144 su 168; seguite 0 → 64 su 168.
- Primo giro sul banco della finestra: 4 partite (seme 1, presa 17 coperta) peggioravano, perché
  la rinumerazione metteva all'inizio la presa nascosta in mezzo e perché, con la briscola pescata
  da me, apre l'avversario anche se la presa 17 non si è vista. Ora si rinumera solo se il tavolo
  non è mai sparito dopo la scelta di chi apre (`vision.blind`, segnato in `lost_table`) e con la
  briscola a me `leader` diventa l'avversario. Caso nuovo
  `covered_window_on_the_last_draw_keeps_following_the_game` (seme 1 `Covered(17, 3)` e
  `CoveredResized(17, 3, 0.75)`): fallisce con l'interruttore, passa ora.
- Banco finestra semi 1-4: seguite 166 → 170 su 220 (75,5% → 77,3%), giocate viste giuste 7681 →
  7743 su 8480 (90,6% → 91,3%), sicure sbagliate 344 invariate; nessuna partita peggiora (confronto
  riga per riga). Tante partite rovinate da coperture di due prese ora arrivano almeno a 20 prese.
- Banco rivincite semi 1-4: giocate giuste 6677 → 6707 su 6720 (99,4% → 99,8%), sicure sbagliate
  23 → 0 (seme 3 `MidTrick(19)`, abbandono a mazzo finito: 0 → 30 giocate giuste, il caso aperto
  del ciclo 8). Partite B intatte invariate (166/168).
- Banco dei lag semi 1-4 e banco prima presa semi 1-40: identici riga per riga.
- Il confronto della CI ha trovato un peggioramento nella sessione `01-release-624` (seme 1,
  `Interrupted`): la partita era già stata ripresa due volte dopo dei buchi (`vision.gaps`), con 12
  giocate sbagliate, e alla presa 18 il mazzo finito rimetteva in corsa il consiglio su una posizione
  sbagliata (`ready_with_wrong_position` 13 → 14), dove prima restava fermo. Ora `deck_ended_early`
  non fa niente se la partita ha già dei buchi ricostruiti: quel caso torna identico alla 0.7.0.9
  (riprodotto e verificato in locale con `compare_session_games`, 22 casi della sessione, nessun
  peggioramento). Le misure sopra sono quelle dopo questa restrizione.
- Test del workspace verdi su Linux (183 dell'app + gli altri crate).

**Cosa resta (prossimi cicli, temi vari).**
- Avvio a mazzo già finito (presa 18, 24 partite): la briscola non si vede mai e l'app resta in
  `Trump` chiedendo di scriverla. Idea: a mazzo finito senza briscola, partire con la briscola
  ignota dedotta dal seme che taglia, o chiederla una volta sola ma seguire intanto le giocate.
- Briscola all'avversario (72 partite, un turno ciascuna): alla presa 18 il consiglio parte ancora
  dal mazzo pieno, perché l'unica prova è la briscola sparita da sotto il mazzo (troppo fragile da
  sola: la briscola sotto il mazzo a volte non si legge). Idea: usare anche la sagoma del mazzo
  (oggi `Scene` non la ha).
- Avvio con le due carte già in tavola (`Both`, 19 partite): una delle due giocate della prima
  presa vista finisce al giocatore sbagliato (non sicura). Estendere `reorder_first_trick` anche
  alla prima presa vista quando non è la presa 1.
- Prima del mazzo finito il consiglio non sa che mancano prese (1184 turni su 1680): l'app non
  può saperlo dallo schermo. Idea concreta: alla prima lettura senza aver visto la distribuzione,
  segnalarlo all'utente ("partita già cominciata?") o trattare le carte come forse uscite.
- Lag a mazzo finito (prese 17-19) e finestra coperta per due prese restano aperti.

## Ciclo 12 — 2026-12-04 18:00 — consolidamento (lag nel finale, prese 17-20)

**Perché questo tema.** Il ciclo 11 era un'esplorazione sull'avvio a partita cominciata, il 10 sul
lag (non due di fila). Nel banco dei lag rimisurato sulla 0.7.0.10 (semi 1-4, 767/800 intatte) 23
dei 33 casi rovinati erano nelle prese 17-19, in tutti e quattro i semi: proprio il finale, dove le
carte dell'avversario si sanno tutte e il consiglio diventa esatto, quindi dove una giocata
scambiata fa più danno. I casi del diario (seme 1 prese 17-19) erano solo una parte.

**Banco nuovo.** `banco_lag_finale` (`assistant/endgame_lag_tests.rs`, ignorato): lo stesso
simulatore del banco dei lag (`lag_game`), solo sulle prese 17-20 ma su 16 partite (40 lag per
partita, 640 in tutto). Variabili `BRIS_FINALE_SEEDS` (default 1-16), `BRIS_FINALE_TUTTI`. Diviso in
due processi (semi 1-8 e 9-16) gira in circa 25 minuti.

**Misura della 0.7.0.10.** Intatte 558/640 (87,2%), punti giusti 584/640, giocate giuste
25400/25600, sicure sbagliate 46.

**Cause (tracciato `BRIS_LAG_TRACE=1`, `DEBUG_PASSI=1`).**
1. Apre l'avversario, il lag nasconde la mia risposta a mazzo finito: la mano si accorcia e basta,
   e `played_from_hand` aspettava 8 letture prima di dire che la carta sparita era la risposta
   (`lead_closed_by_reply` valeva solo con `deck_len >= 2`). Il tavolo vuoto dura 4 letture, poi
   apro la presa dopo: la mia apertura diventava la risposta (due giocate scambiate, punti sbagliati).
2. Apro io, il lag nasconde la risposta dell'avversario a mazzo finito; lui vince e apre la presa
   dopo. `next_opp_play` prendeva la sua apertura, comparsa dopo il tavolo vuoto, per la risposta
   (sicura e sbagliata). `opp_lead_after_lag_seen` valeva solo con il mazzo ancora pieno (prova:
   la pescata) e `resync_from` a mazzo finito non riparte.
3. Presa 17 (ultima pescata), lag su risposta e pescata, l'avversario vince e apre la 18: la mia
   pescata è la briscola, che `opp_lead_after_lag_seen` escludeva (e `deck_len <= 2` lo spegneva):
   si chiedeva la risposta e si perdevano le prese 17-19.

**Correzioni (interruttori).**
- `SENZA_LAG_RISPOSTA_MAZZO_FINITO`: `lead_closed_by_reply` vale anche con `deck_len == 0`, e in
  `played_from_hand` chiude la presa subito (senza le 8 letture) quando la mano si è solo accorciata.
- `SENZA_LAG_RISPOSTA_AVVERSARIA_MAZZO_FINITO`: in `next_opp_play_skipping`, a mazzo finito con la
  mia apertura sparita prima di un tavolo vuoto, una carta dell'avversario vista dopo non è la
  risposta. `opp_lead_after_lag_seen` a mazzo finito usa il tavolo vuoto come prova della presa
  chiusa; `hidden_reply_at_deck_end` ricava la risposta: fra le carte non uscite (tutte sue)
  tolta la sua apertura, l'unica con cui la presa è sua. Se non è unica non fa niente.
- `SENZA_LAG_APERTURA_ULTIMA_PESCATA`: con `deck_len == 2` la pescata che prova la presa chiusa è
  proprio la briscola comparsa nella mia mano; si riparte con `resync_from` come a mazzo pieno.

**Risultato.**
- Casi nuovi `endgame_lag_hiding_my_reply_does_not_swap_the_last_plays` (seme 1 presa 19, schermo
  fermo e catture saltate, e presa 18 con il tavolo vuoto nascosto),
  `endgame_lag_hiding_the_opponent_reply_keeps_his_next_lead` (seme 2 presa 19) e
  `endgame_lag_on_the_last_draw_keeps_the_final_tricks` (seme 1 presa 17): falliscono con gli
  interruttori, passano ora.
- Banco finale (640): intatte 558 → 600 (87,2% → 93,8%), punti giusti 584 → 613 (91,3% → 95,8%),
  giocate giuste 25400 → 25500 su 25600, sicure sbagliate 46 → 19. 42 casi risolti, nessuno peggiora
  (confronto riga per riga).
- Banco dei lag semi 1-4: intatte 767 → 778 su 800 (95,9% → 97,3%), giocate giuste 31945 → 31970,
  sicure sbagliate 12 → 5; nessuna riga peggiora (seme 4 `18:ReplyAndDraw` migliora senza guarire).
- Banco finestra semi 1-4: seguite 170/220 invariate, giocate viste giuste 7743 → 7745, sicure
  sbagliate 344 → 342 (una sola riga cambia, seme 2 `Covered(17, 5)`, e migliora). Banco avvio
  semi 1-8, rivincite semi 1-4 (166/168, 6707/6720) e prima presa semi 1-40 (80/80): identici.
- Test del workspace verdi su Linux (186 dell'app + gli altri crate).
- Il confronto della CI ha bocciato il primo giro: la prova di riserva `riserva-legno-caldo` (carte
  coperte a metà, 19/40 giocate viste) finiva con i punti sbagliati. La risposta dell'avversario alla
  presa 19 non si era vista davvero, ho vinto io e alla presa 20 la mia apertura non si è letta per
  un fotogramma: la sua risposta, vista da sola una volta, sembrava una sua apertura e
  `hidden_reply_at_deck_end` deduceva la risposta sbagliata. Ora la regola vale solo se la sua carta
  si è vista da sola almeno due volte e nessuna mia carta compare dopo il tavolo vuoto
  (`my_card_after_clear`); altrimenti si fa come prima. Riserva 4/4 Ok, casi nuovi verdi, banco
  finale e banco dei lag rimisurati (numeri sopra, una sola partita del banco finale, seme 16
  `18:ReplyAndDraw`, perde il miglioramento e torna com'era). Il banco finestra è misurato prima
  di questa restrizione, che fa solo scattare la regola meno spesso.
- Il secondo giro del confronto ha trovato un peggioramento nella sessione `01-release-624`
  (`TinyTableBare`, seme 1): la mia risposta alla presa 19 non si legge mai, la presa si chiudeva
  subito con `enter`, che chiama `auto_fill` e completa da solo la presa 20, così al mio ultimo turno
  l'app era già a fine partita (`blocked_wrong_phase` 0 → 1, `longest_unavailable_turns` 0 → 1).
  Ora la chiusura immediata a mazzo finito è una funzione a parte (`my_reply_closed_at_deck_end`),
  chiamata in `advance_inner` quando `next_my_play` non trova niente, e registra la risposta con
  `record_entered_card` senza `auto_fill`. La sessione torna identica alla 0.7.0.10; riserva 4/4;
  banco finale e banco dei lag identici al giro prima (numeri sopra).
- Il terzo giro ha trovato `TinyTableBare` seme 2: sul tavolo piccolo la mia apertura della presa 18
  si è letta una volta sola e poi il tavolo è sembrato vuoto per tre letture; la regola sulla
  risposta avversaria nascosta scattava e scambiava le giocate dell'avversario delle prese 18 e 19.
  Ora la regola vuole la mia apertura vista almeno due volte e il tavolo vuoto per almeno due
  letture di fila (`settled_empty_table`). Verificato in locale contro la 0.7.0.10 costruita da
  main: le 33 sessioni del confronto senza peggioramenti, riserva 4/4, banco finale e banco dei lag
  identici al giro prima. Lezione per i prossimi cicli: prima di aprire la PR, far girare in locale
  `run_recognition_matrix` (o almeno le sessioni) contro la release precedente.

**Cosa resta (prossimi cicli, temi vari).**
- Lag nel finale ancora aperti nel banco finale (40 casi): `19:ReplyAndDraw` (13, risposta e tavolo
  vuoto nascosti: non c'è mai un tavolo vuoto che separi le prese, due giocate scambiate) e
  `18:ReplyAndDraw` (9); `19:Reply` semi 9, 11, 15 (l'app si ferma a 18 prese: c'era già prima);
  seme 15 `18:Reply`. Idea per `ReplyAndDraw` a mazzo finito: con la mano accorciata di una carta e
  le carte dell'avversario note, la sequenza delle due prese è una sola (provare con
  `CatchUpSearch`). Non prima di un ciclo su un altro tema.
- Altri temi (prossimo ciclo, esplorazione): falsi positivi del sito durante la distribuzione;
  finestra coperta per due prese; avvio a mazzo già finito senza briscola visibile.

## Ciclo 13 — 2026-12-05 00:00 — esplorazione (finestra coperta per due prese)

**PR aperta all'inizio.** La #108 (0.7.0.11) aveva il confronto rosso: sessione `01-release-624`,
`TinyTableBare` seme 2 (11 peggioramenti: giocate dell'avversario delle prese 18 e 19 scambiate).
Riprodotto in locale (`window_changes_during_whole_games` con `BRIS_WINDOW_SEED=2
BRIS_STRESS_WINDOW=TinyTableBare`, confronto con `compare_session_games.py`) e isolato
l'interruttore (`SENZA_LAG_RISPOSTA_AVVERSARIA_MAZZO_FINITO`). Causa, con una stampa per lettura:
la mia apertura della presa 18 si legge una volta sola (f208), poi sul tavolo piccolissimo la mia
parte non si legge più e sembra vuota; la risposta dell'avversario, vista da sola, passava per la
sua apertura della presa 19. Mentre preparavo la correzione (apertura vista almeno due volte) la
sessione del ciclo 12 ha spinto la sua, equivalente e più stretta (`settled_empty_table`): ho tenuto
la sua, verificato in locale il confronto completo (61 casi, 0 regressioni con la mia variante) e
aperto la mia PR dal suo ramo, come da regole. Auto-merge della #108 già attivo.

**Perché questo tema.** Il ciclo 12 era sul lag, l'11 sull'avvio a partita cominciata, il 10 sul
lag. Passare a un'altra finestra mentre l'avversario pensa è una delle cose più comuni per chi gioca;
nel banco della finestra (`banco_finestra`, 220 partite) misurato sulla 0.7.0.11 restavano 50
partite rovinate, 36 con il tavolo coperto per due prese intere (`Covered(k, 5)` e `Covered(k, 6)`),
spesso con quasi tutte le giocate dopo il ritorno sbagliate e sicure (6/36, 2/36 giuste) e in 8
partite l'app ferma a 17 prese.

**Causa (tracciato `BRIS_FINESTRA_TRACE=1`, seme 1 `Covered(5, 6)`).** L'app aspetta la pescata
della presa 4 quando il tavolo si copre. Durante il buio: pesca 37, gioca 5 (presa 5), pesca 20,
gioca 37 (presa 6), pesca 7. Al ritorno la mano è [25, 20, 7]: manca una carta sola (il 5), le nuove
sono due, esattamente come dopo una presa nascosta. Il 37, pescato e giocato al buio, non si è mai
visto: dalla mano due prese sono indistinguibili da una. `hidden_trick_while_drawing` riprendeva con
una presa (giusto per quello che si vede) e tutte le giocate dopo finivano nella presa precedente,
sicure. Quando il mazzo finiva davvero l'app lo credeva con ancora due carte: `deck_end_seen` lo
vedeva, ma `deck_ended_early` non faceva niente perché la partita aveva già un buco ricostruito
(restrizione del ciclo 11 per la sessione `Interrupted`, che di buchi ne aveva due).

**Soluzioni considerate.**
- Contare le prese dal tempo passato al buio: troppo debole (l'avversario può pensare a lungo e i
  tempi del sito cambiano).
- Leggere l'altezza del mazzo: `Scene` non la ha e sui siti la pila cambia poco fra una presa e due.
- Chiedere all'utente: interrompe la partita proprio quando torna a guardare.
- Scelta: il mazzo finito è una prova sicura del numero di prese fatte (17), e l'app già lo
  riconosce in tre modi (ciclo 11). Con un solo buco nella partita, le prese che mancano stanno lì.

**Correzione (interruttore `SENZA_FINESTRA_PRESE_AL_MAZZO_FINITO`).** In `deck_ended_early`, se la
partita ha esattamente un buco (`vision.gaps.len() == 1`, la ripresa dopo il tavolo coperto), il
mazzo finito si accetta: prese, mazzo e briscola come per l'avvio tardivo, e le giocate registrate
dopo la ripresa (`history[gap].2` in poi) si spostano avanti delle prese mancanti. Con due o più
buchi si fa come prima (la sessione `Interrupted` resta identica).

**Risultato.**
- Caso nuovo `covered_window_for_two_tricks_is_counted_when_the_deck_runs_out`
  (`assistant/hidden_tricks_window_tests.rs`: seme 1 `Covered(5, 6)`, seme 2 `Covered(9, 6)`, seme 4
  `Covered(13, 6)`): fallisce con l'interruttore, passa ora.
- Banco finestra semi 1-4 (prima = 0.7.0.11 con la correzione della #108): seguite 170 → 182 su 220
  (77,3% → 82,7%), giocate viste giuste 7745 → 8081 su 8480 (91,3% → 95,3%), sicure sbagliate
  342 → 195, consiglio sbagliato dopo il ritorno 163/2176 invariato. Coperture di due prese intere
  (`Covered(k, 6)`): seguite 4 → 16 su 20. Partite sotto le 20 prese 15 → 8. 14 righe migliorano,
  nessuna peggiora (confronto riga per riga).
- Banco avvio semi 1-4: identico riga per riga.
- Banco dei lag semi 1-4 (800) e banco dei lag nel finale (640): identici riga per riga (778/800,
  600/640).
- Confronto dei 61 casi in locale (`run_recognition_matrix.py` + `check_recognition_matrix.py`)
  contro la 0.7.0.10 costruita da main: 0 regressioni. Test del workspace verdi su Linux (187
  dell'app + gli altri crate).

**Cosa resta (prossimi cicli, temi vari).**
- Finestra: `Covered(k, 5)` (20 partite): il tavolo torna a metà della seconda presa nascosta, con
  la mia risposta o la sua già in tavola; seme 2 `Covered(5, 3)` e seme 1 `Covered(9, 3)` (12/38 e
  22/38, consiglio sbagliato 7-12 turni): coperture di una presa che `hidden_trick_while_drawing` non
  prende; seme 3 `CoveredResized(*, 3, 0.75)`: 19 prese alla fine (l'ultima presa non si chiude
  dopo una finestra tornata più piccola). Fra il ritorno e il mazzo finito il numero di presa resta
  sbagliato di uno: si potrebbe segnalare "forse una presa in più" al consiglio (`partial_advice`).
- Altri temi (prossimo ciclo, consolidamento o esplorazione): falsi positivi del sito durante la
  distribuzione; avvio a mazzo già finito senza briscola visibile; avvio con le due carte in tavola.
- Lag nel finale `ReplyAndDraw` (22 casi) quando tocca di nuovo al lag.

## Ciclo 14 — 2026-12-05 06:00 — consolidamento (app avviata tardi: ultima pescata all'avversario)

**Perché questo tema.** Il ciclo 13 era sulla finestra coperta, il 12 sul lag nel finale, l'11
un'esplorazione sull'avvio a partita cominciata. Nessuna PR automatica aperta. Rimisurato il banco
avvio sulla 0.7.0.12 (semi 1-8, 168 partite): seguite 64/168, e 72 delle partite non seguite lo
erano per un solo motivo, lo stesso annotato nel ciclo 11: con la briscola all'avversario il
consiglio della presa 18 partiva dal mazzo pieno. È il danno più largo del banco (43% delle partite
avviate tardi) e cade nel finale, dove il consiglio può essere esatto.

**Causa.** Ho vinto la presa 17 e pesco l'ultima carta coperta: per la mano è una pescata come le
altre. L'avversario prende la briscola, che sparisce da sotto il mazzo. `deck_end_seen` riconosceva
il mazzo finito solo dalla briscola in mano mia, dalla presa dopo cominciata senza pescata o dalla
briscola giocata dall'avversario: alla presa 18, che apro io, nessuna delle tre è ancora successa.

**Correzione (interruttore `SENZA_MAZZO_FINITO_BRISCOLA_SPARITA`).** `watch_trump_under_deck` conta
le letture con la briscola sotto il mazzo letta con sicurezza (`trump_under_deck`) e, dall'ultima
volta che si è vista, i tick (al più uno ogni 350 ms) senza briscola con il tavolo vuoto e tre carte
in mano lette con sicurezza, mentre la partita crede il mazzo pieno (`trump_gone`; una briscola
letta, anche male, azzera; le letture con carte in tavola non contano e non azzerano). In
`deck_end_seen`, se tocca a me aprire con tre carte (quelle che la partita mi dà), tavolo vuoto, la
briscola vista almeno 8 volte prima e mancata per almeno 4 tick a tavolo vuoto e mano piena, il
mazzo è finito: prese 17, briscola all'avversario. Per questo caso basta una lettura di
`early_end`, perché la persistenza è già nei 4 tick (nel banco la presa 18 si vede per due letture
prima della mia giocata). Poi `deck_ended_early` fa come per gli altri casi.

**Primo tentativo bocciato dal confronto in locale.** La prima versione contava qualunque lettura
senza briscola con mano e tavolo letti bene (6 tick, più di 2 secondi). Il confronto dei 61 casi
contro la 0.7.0.12 (`run_recognition_matrix.py` + `check_recognition_matrix.py`, in locale) ha
trovato 5 peggioramenti in un solo caso: sito per telefono (`01-mobile-zone`, mazzo app3, seme
91000), partita fallita a 19 prese. Su quel sito le carte in tavola e la pescata coprono la briscola
per tutta la presa (tracciato: briscola assente per 8 letture in ogni presa, poi di nuovo visibile
con la mano piena): alla presa 9 la regola scattava e la partita saltava a 18 prese. Da qui la
restrizione al tavolo vuoto con la mano piena: su quel sito a inizio presa la briscola si vede
sempre. Il caso torna identico alla 0.7.0.12.

**Risultato.**
- Caso nuovo `late_start_sees_the_trump_drawn_by_the_opponent`
  (`assistant/last_draw_trump_tests.rs`: seme 2 `Empty(7)`, seme 4 `Lead(10)`, seme 6
  `Empty(13)`): fallisce con l'interruttore, passa ora.
- Banco avvio semi 1-8: seguite 64 → 125 su 168 (38,1% → 74,4%), consigli sbagliati a mazzo finito
  72 → 0, consigli sbagliati in tutto 1256 → 1184 su 1680; giocate viste giuste 3485/3640 e sicure
  sbagliate 0 invariate. 61 righe migliorano, nessuna peggiora.
- Banco finestra semi 1-4 (prima = interruttore acceso, stesso binario): seguite 182/220 invariate,
  giocate viste giuste 8081 → 8097 su 8480, sicure sbagliate 195 → 187, consigli sbagliati dopo il
  ritorno 163 → 155. 8 righe migliorano (seme 2 `Covered(5, 3)` e simili, seme 4 `Covered(5, 5)` e
  `Covered(13, 5)`), nessuna peggiora.
- Banco dei lag semi 1-4: 778/800 intatte, giocate giuste 31970/32000, sicure sbagliate 5: identico
  alla 0.7.0.12 (stessi totali del ciclo 12 e 13).
- Confronto dei 61 casi in locale contro la 0.7.0.12 costruita da main: 0 regressioni (dopo la
  restrizione; il primo tentativo ne aveva 5, vedi sopra). Test del workspace verdi su Linux (188
  dell'app + gli altri crate).

**Rischio che resta.** Una briscola che non si legge a tavolo vuoto con la mano piena per più di un
secondo, a metà partita, farebbe saltare la partita a 17 prese (con un solo buco ricostruito). Per
questo servono la briscola letta bene almeno 8 volte prima e il turno mio all'inizio di una presa.
Il caso del sito per telefono mostra che il rischio è reale: idea concreta per un ciclo futuro, un
banco con siti che coprono la briscola in modi diversi (animazione della pescata lenta, avatar o
riquadro del punteggio sopra il mazzo, briscola in piedi parzialmente coperta).

**Cosa resta (prossimi cicli, temi vari).**
- Avvio: 43 partite non seguite su 168. Avvio a mazzo già finito (presa 18, 24 partite): la
  briscola non si vede mai e l'app resta in `Trump`; avvio con le due carte in tavola (`Both`, 19
  partite): una giocata della prima presa vista al giocatore sbagliato. Prima del mazzo finito il
  consiglio non sa che mancano prese (1184 turni su 1680): l'app non può saperlo dallo schermo,
  idea: segnalarlo all'utente.
- Finestra: `Covered(k, 5)` e coperture di una presa non riconosciute (seme 2 `Covered(5, 3)`).
- Prossimo ciclo (esplorazione, tema nuovo): falsi positivi del sito (pulsanti, avatar, animazioni
  presi per carte) o il banco dei siti che coprono la briscola; lag nel finale `ReplyAndDraw` (22
  casi) quando tocca di nuovo al lag.

## Ciclo 15 — 2026-12-05 12:00 — esplorazione (movimenti e figure del sito che sembrano carte)

**PR aperta all'inizio.** La #110 (0.7.0.13) aveva tutti i controlli verdi ma non era unita:
unita con l'unione diretta (squash).

**Perché questo tema.** Il ciclo 14 era sull'avvio tardivo, il 13 sulla finestra coperta, il 12
sul lag: i falsi positivi del sito erano proposti dal ciclo 8 e mai affrontati. Su un sito vero il
tavolo non è fatto solo di carte ferme: chi gioca passa il mouse sulla mano e la carta sotto il
mouse si solleva; a presa finita le due carte scivolano verso chi l'ha vinta; la pescata vola dal
mazzo alla mano già scoperta; alcuni siti mostrano la miniatura dell'ultima presa in un angolo.
Ognuna è una carta scoperta dove l'app non se l'aspetta. Come fanno altri lettori di schermo
(bot di poker, script che aspettano la fine di un'animazione): si fidano solo di oggetti fermi, o
aspettano che la regione smetta di cambiare prima di leggerla.

**Banco nuovo.** `banco_sito` (`assistant/site_motion_tests.rs`, ignorato): partite intere sul
tavolo dei banchi (`synth::table`, più `synth::draw_extra_card` aggiunta per disegnare una carta
in più) con un movimento del sito: `Hover(k, alzata)` (la carta che giocherò sollevata di 0,15,
0,3 o 0,5 altezze per sei catture, prese 2, 6, 10, 14, 18), `Sweep(k, 0.3)` (il mouse passa su
tutta la mano), `Collect(k)` (le carte della presa scivolano scoperte verso chi l'ha vinta, a ogni
presa dalla 1 o dalla 9), `DrawFlight(k, catture)` (la mia pescata in volo per 1, 2 o 3 catture,
dalla presa 1 o 9), `LastTrick(k, misura)` (miniatura dell'ultima presa a 0,35 o 0,6 della carta).
33 partite per seme. Variabili `BRIS_SITO_SEEDS` (default 1-4), `BRIS_SITO_ONLY`, `BRIS_SITO_TUTTI`,
`BRIS_SITO_TRACE=1` (tracciato), `BRIS_SITO_CARTA=n` (avvistamenti di una carta nel tracciato).
Un seme dura circa 8 minuti; quattro processi insieme.

**Misura della 0.7.0.13 (semi 1-8, 264 partite).** Seguite 236/264 (89,4%), giocate giuste
9982/10560, sicure sbagliate 281, consigli sbagliati 33/3296. Mouse sulla mano (sollevata anche a
metà carta), carte che scivolano e miniatura dell'ultima presa: 216/216 seguite, nessun errore. Tutti
i 28 casi rovinati sono la pescata in volo con 2 o 3 catture (20/48 seguite con la pescata in
volo); con una cattura sola regge. Danno pesante: fino a 22 giocate sicure sbagliate in una
partita, partite ferme a 12-16 prese.

**Causa (tracciato con `DEBUG_PASSI=1`, seme 1 `DrawFlight(9, 2)`).** L'app aspetta la mia
pescata (`Step::Draw(1)`) e la carta in volo si legge in tavola (prima dalla parte dell'avversario,
poi dalla mia), mai in mano. `next_draw` ha il rimedio per il lag che nasconde pescata e giocata:
"devo ancora pescare ma la presa dopo è già cominciata: la carta nuova in tavola è la pescata,
giocata prima che la vedessi in mano". Alla seconda lettura in tavola la carta in volo passava per
pescata e, nella stessa lettura, `next_my_play` la registrava come mia apertura della presa dopo,
sicura. Poi l'app aspettava la risposta dell'avversario, che non arrivava.

**Soluzioni provate.**
1. Escludere dal rimedio le carte viste da tutte e due le parti del tavolo (prima dalla sua, poi
   dalla mia): guarisce i semi 1 e 3 ma non il 2 (la carta in volo si legge solo dalla mia parte)
   e peggiora il seme 4 (2/40 giocate giuste). Scartata.
2. Scelta: guardare la posizione. `Sightings::table_places` tiene le ultime due posizioni di ogni
   carta letta in tavola; `moved_on_table` dice se fra le due il centro si è spostato di più di un
   terzo della misura della carta. Una carta giocata resta ferma, la pescata in volo si sposta: nel
   rimedio di `next_draw` una carta che si è mossa non è la pescata giocata, si aspetta di vederla
   in mano (interruttore `SENZA_PESCATA_IN_VOLO`). Il rimedio per il lag resta com'era per le carte
   ferme.

**Risultato.**
- Caso nuovo `drawn_card_flying_to_the_hand_is_not_a_play` (seme 1 e 3 `DrawFlight(9, 2)`, seme 4
  `DrawFlight(1, 2)`): fallisce con l'interruttore, passa ora.
- Banco del sito semi 1-8: seguite 236 → 264 su 264 (89,4% → 100%), con la pescata in volo 20 → 48
  su 48 (41,7% → 100%), giocate giuste 9982 → 10560 su 10560 (94,5% → 100%), sicure sbagliate
  281 → 0, consigli sbagliati 33 → 0. 28 righe migliorano, nessuna peggiora.
- Banco dei lag semi 1-4: 778/800 intatte, giocate giuste 31970/32000, sicure sbagliate 5:
  identico alla 0.7.0.13. Banco finestra semi 1-4: seguite 182/220, giocate viste giuste
  8097/8480, sicure sbagliate 187, consigli sbagliati dopo il ritorno 155/2176: identico (la
  finestra ridimensionata sposta le carte, ma fra due letture della stessa grandezza no).
- Confronto dei 61 casi in locale (`run_recognition_matrix.py` + `check_recognition_matrix.py`)
  contro la 0.7.0.13 costruita da main: 0 regressioni. Test del workspace verdi su Linux (189
  dell'app + gli altri crate). Nota: `run_recognition_matrix.py` toglie le variabili `SENZA_*`,
  quindi il riferimento va compilato a parte (worktree di main con `CARGO_TARGET_DIR` separata).

**Cosa resta (prossimi cicli, temi vari).**
- Banco del sito da allargare: distribuzione iniziale animata (carte che volano coperte e si
  girano in mano), carta dell'avversario che arriva girata e piccola insieme alla pescata in volo,
  pescata in volo anche per l'avversario a mazzo quasi finito (la briscola che vola scoperta verso
  di lui), tavoli diversi (`Look` con mazzo a destra o in alto, dove la strada della pescata passa
  sopra i posti delle carte giocate).
- Avvio: a mazzo già finito (24 partite su 168) e con le due carte in tavola (19).
- Finestra: `Covered(k, 5)` e coperture di una presa non riconosciute.
- Lag nel finale `ReplyAndDraw` (22 casi) quando tocca di nuovo al lag.

## Ciclo 16 — 2026-12-05 18:00 — consolidamento (finestra coperta per una presa che dalla mano non si vede)

**PR aperte all'inizio.** Nessuna PR `auto/` aperta: la #111 (0.7.0.14) era già unita e
pubblicata. Nel registro mancava il blocco della 0.7.0.14: aggiunto in questo ciclo.

**Perché questo tema.** Il ciclo 15 era sui movimenti del sito, il 14 sull'avvio tardivo, il 13
sulla finestra coperta per due prese, il 12 sul lag. Rimisurato il banco finestra sulla 0.7.0.14
(semi 1-4, 220 partite): 38 partite non seguite, 187 giocate sicure sbagliate. Il danno più grosso
per singola partita (14/38 e 22/38 giocate viste giuste, 8-12 sicure sbagliate, 7-11 consigli
sbagliati) era il tavolo coperto per una presa sola (seme 2 `Covered(5, 3)`, seme 1 `Covered(9, 3)`
e le stesse con la finestra tornata scalata): il caso più comune nelle partite vere (si guarda
un'altra finestra per qualche secondo mentre l'avversario pensa).

**Causa (tracciato `BRIS_FINESTRA_TRACE=1`).** Il tavolo si copre mentre l'app aspetta la mia
pescata. Al buio: pesco X, apro la presa con X, l'avversario risponde, peschiamo tutti e due. Al
ritorno la mano è quella di prima più una carta nuova: per `hidden_trick_while_drawing` e `resync`
è identica a una pescata normale (nessuna carta mancante, una sola nuova), e X non si è mai visto.
L'app resta indietro di una presa: tutte le giocate dopo finiscono nella presa precedente, sicure.
- Seme 2 presa 5, la presa nascosta la vince l'avversario: al ritorno tocca a lui aprire, mentre
  l'app aspetta la mia apertura. La sua carta in tavola diventava la risposta alla mia apertura.
- Seme 1 presa 9, la vinco io: al ritorno apro io come l'app si aspetta. Dallo schermo non c'è
  nessuna prova finché il mazzo non finisce; lì `deck_ended_early` contava le prese giuste ma non
  spostava le giocate, perché la partita non aveva buchi registrati (`gaps` vuoto) e il tratto al
  buio (`blind`) impediva lo spostamento di tutte le giocate.

**Soluzioni considerate.** Contare le prese dal tempo al buio (debole, vedi ciclo 13); segnare il
consiglio come parziale dopo ogni tratto al buio (cambia il consiglio anche quando non c'è nessuna
presa nascosta, e sono la maggior parte dei casi); scelte: le due prove che la partita dà davvero,
l'avversario che apre quando toccava a me, e il mazzo finito.

**Correzione.**
1. `hidden_trick_before_my_lead` (interruttore `SENZA_FINESTRA_PRESA_PRIMA_DELLA_MIA_APERTURA`):
   dopo un tratto al buio cominciato a questo numero di prese (`gap_tricks`, segnato quando il
   tavolo smette di vedersi), tocca a me aprire con il mazzo ancora con almeno 4 carte, la mia
   parte del tavolo è vuota, in mano ci sono esattamente le mie tre carte lette con sicurezza e
   dalla sua parte c'è una carta sicura, ferma per almeno due letture, mai vista in mano né dalla
   mia parte, che non è la briscola: si conta una presa nascosta vinta dall'avversario (prese +1,
   mazzo -2, apre lui; le carte di quella presa restano ignote come per gli altri buchi) e la sua
   carta si registra come apertura.
2. `blind_marks` (interruttore `SENZA_FINESTRA_PRESA_NASCOSTA_AL_MAZZO_FINITO`): per ogni tratto al
   buio dopo la scelta di chi apre si segna quante giocate erano registrate. In `deck_ended_early`,
   se la partita non ha buchi registrati e c'è stato un solo tratto al buio, le giocate registrate
   dopo quel punto si spostano avanti delle prese mancanti (come per il buco unico del ciclo 13).

**Risultato.**
- Casi nuovi (`assistant/hidden_trick_lead_tests.rs`):
  `hidden_trick_won_by_the_opponent_is_counted_when_he_leads` (seme 2 `Covered(5, 3)` e
  `CoveredResized(5, 3, 0.75)`) e `hidden_trick_won_by_me_is_placed_when_the_deck_runs_out` (seme 1
  `Covered(9, 3)` e `CoveredResized(9, 3, 1.3)`): falliscono con gli interruttori, passano ora.
- Banco finestra semi 1-4 (prima = 0.7.0.14): giocate viste giuste 8097 → 8417 su 8480
  (95,5% → 99,3%), sicure sbagliate 187 → 22, partite seguite 182 → 186 su 220 (82,7% → 84,5%),
  consigli sbagliati dopo il ritorno 155 → 111 su 2176. 16 righe migliorano, nessuna peggiora. La
  seconda correzione aiuta anche molte coperture `Covered(k, 5)` (il tavolo torna a metà della
  seconda presa): seme 2 `Covered(2, 5)` 8 → 36 su 37, seme 3 `Covered(5, 5)` 14 → 35.
- Banco dei lag semi 1-4: 778/800 intatte, giocate giuste 31970/32000, sicure sbagliate 5:
  identico alla 0.7.0.14. Banco avvio semi 1-8: 125/168 seguite, giocate viste giuste 3485/3640,
  sicure sbagliate 0, consigli sbagliati 1184/1680: identico al ciclo 14. Banco del sito semi 1-4:
  132/132 seguite, 5280/5280 giocate giuste.
- Confronto dei 61 casi in locale (`run_recognition_matrix.py` + `check_recognition_matrix.py`)
  contro la 0.7.0.14 costruita da main: 0 regressioni.

**Cosa resta (prossimi cicli, temi vari).**
- Finestra: con la presa nascosta vinta da me il numero di presa resta indietro di uno fra il
  ritorno e il mazzo finito (consiglio sbagliato 6-7 turni nei semi 1 `Covered(9, 3)` e simili).
  Una prova possibile prima del mazzo finito: la briscola sotto il mazzo che sparisce una presa
  prima del previsto, o l'avversario con una carta in più o in meno a fine partita. Restano anche
  seme 3 `CoveredResized(*, 3, 0.75)` (19 prese, l'ultima presa non si chiude) e le coperture
  `Covered(17, 6)` (17-18 prese).
- Avvio: a mazzo già finito (24 partite su 168) e con le due carte in tavola (19).
- Banco del sito: distribuzione animata, carta dell'avversario che arriva girata, tavoli con il
  mazzo in altri posti.
- Lag nel finale `ReplyAndDraw` (22 casi) quando tocca di nuovo al lag.

## Ciclo 17 — 2026-12-06 00:00 — esplorazione (colori dello schermo: luce notturna, HDR, luminosità)

**PR aperte all'inizio.** La #112 (0.7.0.15) aveva il controllo `test` fallito su
`vision::tests::placement_requires_matching_fresh_frame_and_healthy_capture`, un test che dipende
dai tempi (`now` preso prima di creare il lettore, che segna la sua ora dopo): niente a che fare
con la PR. Rilanciato il job fallito: verde, e l'auto-merge l'ha unita (release 0.7.0.15).

**Perché questo tema.** Il ciclo 16 era sulla finestra coperta, il 15 sui movimenti del sito, il
14 sull'avvio tardivo, il 13 di nuovo sulla finestra, il 12 sul lag. Gli errori di lettura delle
carte non erano più stati guardati dal ciclo 1 (compressione e zoom). Una cosa che succede davvero
a chi gioca la sera e che nessun banco misurava: i filtri di colore che il sistema mette su tutto
lo schermo. La luce notturna di Windows (e f.lux, Night Shift) toglie blu e un po' di verde; con
Windows in HDR i siti normali appaiono slavati (neri grigi, bianchi non pieni, colori smorti);
luminosità e gamma cambiano da monitor a monitor. Chi fa visione su schermi diversi di solito
bilancia il bianco sulle zone chiare poco colorate (come fa già `Paper::of`) o allarga
l'istogramma (`exposure::recover`): il dubbio era se reggono anche quando il tavolo stesso
diventa poco colorato.

**Banco nuovo.** `banco_colore_schermo` (`vision/display_color_tests.rs`, ignorato): 12 filtri
su tutto lo schermo (originale; luce notturna forza 25, 50, 75, 100; schermo freddo 9300K; HDR
`38 + 190·v^0,85`; scuro; chiaro; smorto con il 55% della saturazione; luce notturna 50 + HDR;
luce notturna 75 + scuro), 4 tavoli (panno, legno, mare, carte piccole con le scritte del sito),
2 stili di carte, 4 distribuzioni: 2304 carte (mano, tavola e briscola). Variabili `BRIS_COLORE`,
`BRIS_COLORE_ASPETTO`, `BRIS_COLORE_VERBOSO=1`, `BRIS_COLORE_SALVA=dir`. Circa 10 minuti.

**Misura della 0.7.0.15.** 2287/2304 giuste e sicure (99,3%), 0 sbagliate, 17 perse. Luce notturna
a tutte le forze, schermo freddo, HDR, scuro e chiaro: tutto giusto (i margini scendono, per
esempio 7,1 → 5,8, ma restano larghi). Le 17 perse sono tutte la briscola sotto il mazzo: 8 su 8
sul legno con lo schermo smorto, 8 su 8 sul legno con luce notturna + HDR, 1 con le carte piccole
con luce notturna + HDR. Danno vero: senza briscola l'app chiede di scriverla a mano a inizio
partita.

**Causa (`prove_una_per_una` con `TEMPI=1`).** Con i colori smorti il legno chiaro diventa grigio
chiaro e passa per carta in `Paper::is` (saturazione sotto la soglia, più chiaro di 190): il 42-64%
dello schermo è "carta" (5% sullo schermo originale). La prova 0 (bianco solito) trova la mano e
le carte in tavola, che hanno la cornice, ma la parte scoperta della briscola sotto il mazzo si
fonde col tavolo. Trova 5 carte (almeno 3) e quindi le altre prove non partono. Il bianco severo
(prova 4) o quello più scuro (prova 1) la trovano, intera e riconosciuta bene.

**Soluzioni provate.**
1. Bianco severo per la briscola appena manca, sempre: guarisce 15 casi su 17, ma su un sito con
   la briscola dritta (nessuna carta di traverso, il mazzo c'è) farebbe tre prove in più a ogni
   lettura, circa 300 ms l'una su questa macchina. Scartata così com'era.
2. Limitata ai tavoli che sembrano carta (almeno il 25% dello schermo): restava fuori il caso con
   le carte piccole (18%, le scritte del sito sono bianche anche sullo schermo originale, 17%).
3. Scelta: `trump_from_strict_white` (interruttore `BRIS_SENZA_BRISCOLA_SCHERMO_SMORTO`): se
   almeno un ottavo dello schermo passa per carta, nessuna carta trovata è di traverso e c'è un
   mazzo coperto (un dorso grande come una carta più in basso della riga dei dorsi
   dell'avversario), si riprovano il bianco severo, quello appena meno severo e quello più scuro;
   si prende solo una carta di traverso della misura giusta, con punteggio almeno 0,7, attaccata
   al mazzo e lontana dalle carte già trovate. Se nessuna prova la trova, si riprova solo dopo 8
   letture (`TRUMP_RETRY_EVERY`), così i siti con la briscola dritta non rallentano. Sugli schermi
   originali la briscola si trova già con la prova 0 e la funzione non fa niente.

**Risultato.**
- Caso nuovo `trump_under_the_deck_is_read_on_a_washed_out_wood_table` (smorto e luce notturna +
  HDR, legno e carte piccole, 2 stili, 4 distribuzioni): fallisce con l'interruttore, passa ora.
- Banco colore: 2287 → 2304 su 2304 (99,3% → 100%); briscola con i due filtri 47 → 64 su 64
  (73,4% → 100%), sul legno 0 → 16 su 16. Nessuna riga peggiora.
- Confronto dei 61 casi in locale (`run_recognition_matrix.py` + `check_recognition_matrix.py`)
  contro la 0.7.0.15 costruita da main: vedi PR.

**Cosa resta (prossimi cicli, temi vari).**
- Lettura: il banco colore regge, ma i margini scendono parecchio con i colori smorti (fino a 2,1
  sulla briscola). Allargarlo alle carte piccole su legno (`legno-piccole` della matrice) con i
  filtri, e allo schermo smorto insieme al JPEG (streaming in HDR).
- Finestra: con la presa nascosta vinta da me il numero di presa resta indietro di uno fino al
  mazzo finito (ciclo 16).
- Avvio: a mazzo già finito (24 partite su 168) e con le due carte in tavola (19).
- Banco del sito: distribuzione animata, carta dell'avversario che arriva girata.
- Lag nel finale `ReplyAndDraw` (22 casi) quando tocca di nuovo al lag.

## Ciclo 18 — 2026-12-06 06:00 — consolidamento (lag nel finale: risposta e tavolo vuoto nascosti)

**PR aperte all'inizio.** Nessuna PR `auto/` aperta: la #113 (0.7.0.16) era già unita e
pubblicata. Nel registro mancava il blocco della 0.7.0.16: aggiunto in questo ciclo.

**Perché questo tema.** Il ciclo 17 era un'esplorazione sui colori dello schermo, il 16 sulla
finestra coperta, il 15 sui movimenti del sito, il 14 sull'avvio tardivo, il 13 sulla finestra: il
lag non si toccava dal ciclo 12. Rimisurato il banco finale sulla 0.7.0.16 (prese 17-20, 16
partite, 640 casi): 600/640 intatte, punti giusti 613/640, 19 giocate sicure sbagliate. Il caso più
frequente dei 40 rimasti è `19:ReplyAndDraw` con le catture saltate (13 partite su 16, fino a due
giocate scambiate e i punti finali sbagliati in 8): proprio l'ultima presa, dove il consiglio è
esatto. Nelle partite vere è il lag più facile da incontrare nel finale: senza pescata il tavolo
resta vuoto per un attimo, e basta un secondo senza catture (computer occupato, coda piena) per
non vederlo mai.

**Cause (tracciato `BRIS_LAG_TRACE=1`, `DEBUG_PASSI=1`).** Senza un tavolo vuoto fra la presa 19 e
la 20, nessuna delle regole del ciclo 12 scatta (tutte chiedono il tavolo vuoto o la pescata). Tre
forme:
1. Apre l'avversario, il lag nasconde la mia risposta e il tavolo vuoto, vinco e apro la 20 (semi
   1, 3, 10, 12, 14, 16): alla prima lettura la mano è vuota e dalla mia parte c'è una delle mie due
   carte, che diventava la risposta; la risposta vera finiva nella presa 20.
2. Apro io, lui risponde e vince, apre la 20 (semi 2, 4, 7, 15): la sua apertura da sola diventava
   la risposta, sicura e sbagliata.
3. Apro io, vinco e apro la 20 con l'ultima carta (semi 8, 9, 11): la sua risposta della presa 20
   diventava quella della presa 19. Nel seme 11 la mia ultima carta compare proprio dove c'era la
   mia apertura e la media delle letture (`smooth`) la faceva leggere come l'apertura (5 letture
   della carta sbagliata, sicure).

**Idea.** Nel lag con le catture saltate l'app non riceve letture per qualche secondo: quella pausa
è una prova come il tavolo vuoto. Come nel tracking con fotogrammi persi, un salto nel tempo fra due
osservazioni dice che lo stato può essere cambiato del tutto, e allora la continuità (stessa carta
nello stesso posto, presa ancora aperta) non va presunta.

**Correzione (interruttori `SENZA_LAG_PAUSA_MAZZO_FINITO` e `SENZA_LAG_PAUSA_SENZA_MEDIA`).**
- `Sightings::note_time` segna la prima lettura dopo una pausa di almeno `LAG_PAUSE_MS` (1200 ms)
  in `pause_at`. `gone_in_pause(carta)`: la carta letta in tavola almeno due volte non si è più vista
  dalla pausa, e dopo la pausa non c'è stato un tavolo vuoto.
- Forma 2: `opp_lead_after_lag_seen` e il filtro `closed` di `next_opp_play_skipping` a mazzo finito
  accettano la pausa al posto del tavolo vuoto; la risposta si ricava con `hidden_reply_at_deck_end`.
- Forma 1: `reply_hidden_at_deck_end` (in `next_my_play`), alla prima lettura dopo la pausa: mano
  vuota, la sua carta sparita, dalla mia parte una delle mie due carte comparsa dopo la pausa; la
  risposta è l'altra, mai vista in tavola, se con quella la presa è mia.
- Forma 3: `my_lead_after_close` (prima `after_clear`) accetta la pausa come separazione;
  `hidden_reply_before_my_last_lead` ricava la risposta: l'unica sua carta, fra quelle non viste
  dopo la mia nuova apertura, con cui la presa è mia.
- `smooth`: a mazzo finito, alla prima lettura dopo una pausa, se la lettura nuova dice con
  sicurezza un'altra carta di quella di prima nello stesso posto, la media non si fa.

**Primo tentativo bocciato dal banco finestra.** La prima versione toglieva la media dopo ogni
pausa, a qualunque punto della partita: il banco finestra (prima/dopo sullo stesso binario) ha
trovato tre righe peggiori (seme 1 `Covered(2, 5)` da 35/37 a 14/37 giocate viste giuste con 13
sicure sbagliate, seme 4 `Covered(2, 5)` e seme 2 `Covered(9, 5)` con 6-11 consigli sbagliati in
più). Anche togliendo la media solo per le carte che cambiano il seme 1 restava rotto: al ritorno
dopo la finestra coperta la media tiene ferme le carte rimaste dov'erano. Ristretta al mazzo
finito: banco finestra identico riga per riga alla 0.7.0.16, banco finale uguale al primo giro.

**Risultato.**
- Casi nuovi (`assistant/deck_end_pause_tests.rs`):
  `deck_end_lag_hiding_my_reply_and_the_clear_table_keeps_my_last_lead` (semi 1, 3, 10),
  `deck_end_lag_hiding_the_opponent_reply_and_the_clear_table_keeps_his_last_lead` (semi 2, 4, 15),
  `deck_end_lag_hiding_the_opponent_reply_before_my_last_lead` (semi 8, 9, 11): falliscono con
  `SENZA_LAG_PAUSA_MAZZO_FINITO=1` (il terzo anche con `SENZA_LAG_PAUSA_SENZA_MEDIA=1`), passano ora.
- Banco finale (640, prima = 0.7.0.16): intatte 600 → 611 (93,8% → 95,5%), punti giusti 613 → 623
  (95,8% → 97,3%), giocate giuste 25500 → 25539 su 25600, sicure sbagliate 19 → 7. `19:ReplyAndDraw`
  con giocate e punti giusti 3 → 16 su 16 (6 restano non intatte per un turno di consiglio vecchio,
  quello che cade dentro il lag, come nei casi del ciclo 7). Migliorano anche 4 righe
  `18:ReplyAndDraw` (semi 6, 7, 15, 16). Nessuna riga peggiora.
- Banco dei lag semi 1-4 (prima = 0.7.0.16): intatte 778 → 780 su 800, giocate giuste 31970 →
  31978, sicure sbagliate 5 → 3; migliorano solo righe `19:ReplyAndDraw`, nessuna peggiora. Banco
  finestra semi 1-4 (186/220 seguite, 8417/8480 giocate viste giuste) identico riga per riga; banco
  avvio semi 1-8 (125/168, 3485/3640, 0 sicure sbagliate, 1184/1680) identico nei totali. Il banco
  del sito e il banco colore non hanno pause nelle letture: le regole nuove non scattano.
- Confronto dei 61 casi in locale (`run_recognition_matrix.py` + `check_recognition_matrix.py`)
  contro la 0.7.0.16 costruita da main: 0 regressioni.

**Cosa resta (prossimi cicli, temi vari).**
- Lag nel finale (29 casi nel banco finale): `18:ReplyAndDraw` (5: con tre carte a testa la mano
  non dice quale delle mie carte era la risposta), `19:Reply` con l'app ferma a 18 prese (semi 8,
  9, 11, 15, schermo fermo e catture saltate: c'era già prima), `17:ReplyAndDraw` (semi 4, 6, 7).
  Non prima di un ciclo su un altro tema.
- La pausa delle letture potrebbe servire anche prima del mazzo finito, ma lì il banco finestra
  peggiora se si tocca la media: va studiato su un banco con le catture saltate a metà partita.
- Altri temi (prossimo ciclo, esplorazione): avvio a mazzo già finito (24 partite su 168) o con le
  due carte in tavola (19); finestra coperta con la presa nascosta vinta da me (numero di presa
  indietro di uno fino al mazzo finito); filtri di colore insieme al JPEG e carte piccole sul legno.

## Ciclo 19 — 2026-12-06 12:00 — esplorazione (app avviata con la presa già in tavola)

**PR aperte all'inizio.** Nessuna PR `auto/` aperta: la #114 (0.7.0.17) era già unita e
pubblicata.

**Perché questo tema.** Il ciclo 18 era sul lag nel finale, il 17 sui colori dello schermo, il 16
sulla finestra coperta, il 15 sui movimenti del sito: l'avvio tardivo non si toccava dal ciclo 14.
Rimisurato il banco avvio sulla 0.7.0.17 (semi 1-8, 168 avvii): 125/168 seguite. Le 43 partite non
seguite sono di due tipi: 24 avvii a mazzo già finito (presa 18, la briscola non si vede mai e
l'app chiede di scriverla) e 19 avvii con le due carte della presa già in tavola (`Both`). Il
secondo è il più comune nelle partite vere: si apre l'app, o si preme Avvia, mentre il sito mostra
ancora la presa appena giocata, a qualunque punto della partita, anche alla prima presa.

**Banco nuovo.** `banco_avvio_due_carte` (`assistant/late_start_both_tests.rs`, ignorato): l'app
parte con le due carte di una presa in tavola, a ogni presa dalla 1 alla 17, semi 1-8 (136 avvii;
il banco avvio prova solo le prese 2, 4, 7, 10, 13, 16, 18). Usa `late_game` del banco avvio.
Variabili `BRIS_DUE_CARTE_SEEDS` (default 1-8), `BRIS_DUE_CARTE_PRESA=k`, `BRIS_DUE_CARTE_TUTTI=1`;
il tracciato è quello del banco avvio (`BRIS_AVVIO_TRACE=1`). Circa 4 minuti con quattro processi.

**Misura della 0.7.0.17.** Seguite 72/136 (52,9%), giocate viste giuste 3016/3128, sicure sbagliate
0. In ogni partita non seguita manca una sola giocata: quelle della prima presa vista.

**Causa (tracciato con `DEBUG_PASSI=1`, seme 4 `Both(2)`).** In mano ci sono due carte, quindi
`first_player` suppone che abbia aperto io (giusto: la presa poi si riordina con
`reorder_first_trick` se chi apre dopo lo smentisce). `next_draw` cerca la mia apertura, cioè la
terza carta della mia mano iniziale, con `first_table_card`: la prima carta comparsa in tavola e, a
pari merito, quella letta con più margine. Le due carte compaiono nella stessa lettura, e metà delle
volte vinceva la carta dell'avversario (la lettura della scena era giusta: la sua dalla sua parte).
La sua carta entrava nella mia mano e la mia passava a lui: le due giocate registrate al giocatore
sbagliato, non sicure. Il danno non si ferma lì: finché la carta in più restava nella mia mano la
posizione era sbagliata, e nel seme 7 `Both(7)` alla presa 8 l'app aspettava la mossa
dell'avversario quando toccava a me. Alla presa 1 (semi 7 e 8) il consiglio era sbagliato in 14-17
turni su 19, anche nelle ultime prese.

**Correzione (interruttore `SENZA_AVVIO_DUE_CARTE_MIA_PARTE`).** `my_first_table_card`: se ho aperto
io e le carte comparse per prime in tavola sono due, comparse insieme, la mia apertura è quella vista
dalla mia parte del tavolo (mai dalla sua). Con una carta sola, o con le carte comparse una dopo
l'altra, niente cambia.

**Risultato.**
- Caso nuovo `late_start_with_both_cards_on_the_table_keeps_each_card_to_its_player` (seme 7
  `Both(1)`, seme 4 `Both(2)` e `Both(16)`, seme 1 `Both(4)`, seme 5 `Both(7)`, seme 2 `Both(13)`):
  fallisce con l'interruttore, passa ora.
- Banco due carte (136, prima = interruttore acceso, stesso binario): seguite 72 → 128
  (52,9% → 94,1%), giocate viste giuste 3016 → 3072 su 3128 (96,4% → 98,2%); avvio alla presa 1:
  consigli sbagliati 31 → 0 su 152 turni, a mazzo finito 4 → 0. 56 righe migliorano, nessuna
  peggiora. Gli 8 avvii rimasti sono tutti `Both(17)`: nel banco, a presa 17 chiusa, il mazzo e la
  briscola sono già spariti (la pescata è fatta subito), quindi è l'avvio a mazzo finito.
- Banco avvio semi 1-8 (prima = 0.7.0.17): seguite 125 → 144 su 168 (74,4% → 85,7%), giocate viste
  giuste 3485 → 3504 su 3640 (95,7% → 96,3%), sicure sbagliate 0, consigli sbagliati a mazzo finito
  0. I consigli sbagliati prima del mazzo finito salgono 1184 → 1200 su 1680: sono i turni che prima
  non si contavano perché l'app era al passo sbagliato (aspettava l'avversario), e ora che il passo è
  giusto contano come gli altri turni dopo un avvio tardivo (l'app non può sapere quante prese
  mancano).
- Banco prima presa semi 1-40 (80/80 intatte), banco rivincite semi 1-4 e banco finestra semi 1-4
  (186/220 seguite, 8417/8480 giocate viste giuste): identici riga per riga con e senza
  l'interruttore.
- Confronto dei 61 casi (`run_recognition_matrix.py` + `check_recognition_matrix.py`) contro la
  0.7.0.17 costruita da main: risultato nella PR #115 (lo ripete anche la CI).

**Cosa resta (prossimi cicli, temi vari).**
- Avvio a mazzo già finito (24 avvii su 168, più i `Both(17)`): la briscola non si vede mai e l'app
  resta in `Trump`, senza seguire le giocate finché non la si scrive. Idee: seguire intanto le
  giocate con la briscola ignota e ricalcolare chi vince le prese appena la si scrive; dedurre il
  seme quando una carta più bassa di un altro seme vince la presa.
- Prima del mazzo finito il consiglio dopo un avvio tardivo non sa quante prese mancano (1200 turni
  su 1680): segnalarlo all'utente o contare le prese dal mazzo (la sagoma del mazzo che si accorcia).
- Finestra: presa nascosta vinta da me (numero di presa indietro di uno fino al mazzo finito).
- Lettura: filtri di colore insieme al JPEG, carte piccole sul legno.
- Lag nel finale (`18:ReplyAndDraw`, `19:Reply`) non prima di un ciclo su un altro tema.
