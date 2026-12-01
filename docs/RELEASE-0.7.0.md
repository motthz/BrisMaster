# BrisMaster 0.7.0

## Storico: la giocata dell'avversario vista per poco

- La carta dell'avversario vista solo mentre arriva in tavola (ancora in movimento, più piccola o girata) non si perde più: si ricorda per la presa in corso e si usa se la presa si chiude prima che si fermi.
- Una carta storta dentro un rettangolo dritto, scartata solo per la cornice, si rilegge girata.
- A mazzo finito, quando la mia carta sparisce dal tavolo la presa è chiusa: se la giocata dell'avversario non si è vista, l'app la chiede invece di restare ferma.
- Risposte brevi in zona calibrata e letture contraddette corrette (PR #95).

## Carte simili (7 e 5, 5 e 4, 6 e 4, 3 e 2)

- Quando una carta a semi somiglia anche a un'altra dello stesso seme con un numero vicino, il ritaglio si riallinea a ciascuna delle due prima di scegliere: un ritaglio spostato di pochi pixel tagliava proprio la fila di semi che le distingue. A parità quasi perfetta decidono i semi contati.
- La rifinitura della posizione non può più cambiare una carta a semi in un'altra simile senza questo confronto.

## Siti senza cornice bianca

- La carta della mano rimasta fra due carte lette si cerca nel posto vuoto.
- Due carte in tavola una sopra l'altra che si toccano appena si separano.

## Risultati di verifica

- Nuovo banco delle carte simili (6400 letture su otto tavoli): errori sicuri da 14 a 8 (esclusi i tavoli con carte minuscole).
- Partite con la risposta dell'avversario vista solo in volo: perse da 34 a 15 su 96.
- Invariati o migliori partita per partita rispetto alla 0.6.26: 96 partite sui dodici siti (57 perfette, perse da 11 a 9, giocate date al giocatore sbagliato da 10 a 8), banco varianti 51/76 senza giocate date al giocatore sbagliato.

## Ancora aperto

- Carte piccole su legno e carte senza bordo con la risposta vista solo in volo.
- Carta in volo che tocca le carte coperte dell'avversario.
