# BrisMaster 0.7.0.16

## Schermo smorto o in HDR: la briscola sotto il mazzo si legge anche sul tavolo di legno

- Molti giocano la sera con la luce notturna di Windows accesa, con il monitor in HDR (i siti normali appaiono slavati, con i neri grigi) o con i colori abbassati. Un banco nuovo misura la lettura delle carte con questi filtri su tutto lo schermo: luce notturna a quattro intensità, schermo freddo, HDR, schermo scuro o chiaro, colori smorti e due combinazioni.
- Luce notturna, HDR, schermo scuro e chiaro da soli non fanno sbagliare nessuna carta. Con i colori smorti, o con la luce notturna insieme all'HDR, il legno chiaro del tavolo diventa grigio chiaro quasi come la carta: la parte scoperta della briscola sotto il mazzo si confondeva con il tavolo e non si trovava, e l'app chiedeva di scriverla a mano.
- Ora, quando il tavolo sembra carta, c'è il mazzo coperto e nessuna briscola di traverso, l'app riprova con un bianco più severo che stacca la briscola dal tavolo. La ricerca in più parte solo in quel caso, e se non trova niente aspetta qualche lettura prima di riprovare, così non rallenta i siti con la briscola dritta.

## Risultati di verifica

Banco nuovo del colore dello schermo (12 filtri, 4 tavoli, 2 mazzi, 2304 carte):

- Carte lette giuste e sicure: 2287 su 2304 (99,3%) → 2304 su 2304 (100%). Nessuna carta sbagliata, né prima né dopo.
- Briscola letta con i colori smorti o con luce notturna e HDR: 47 su 64 (73,4%) → 64 su 64 (100%); sul tavolo di legno, con quei due filtri, non si leggeva mai: 0 su 16 → 16 su 16.
- Con gli altri filtri e senza filtri: identico (tutte giuste).

Confronto del riconoscimento sui 61 casi: nessun peggioramento.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
