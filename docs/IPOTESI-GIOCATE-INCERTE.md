# Alternative per una risposta incerta

Base PR #83 (`65b4361`). Quando si vede la nostra apertura e la risposta avversaria ha un margine debole, il motore conserva due o tre identità compatibili per un massimo di otto letture dopo l'ultima osservazione. Aspetta di vedere il tavolo vuoto e poi confronta le alternative con la mano e l'eventuale nuova apertura. Scrive la risposta solo se rimane una posizione compatibile. Il consiglio provvisorio è informativo e appare quando tutte le posizioni rimaste sono al nostro turno e il motore suggerisce la stessa mossa per ciascuna. Il calcolo avviene in un thread separato.

La finestra copre una risposta alla nostra apertura e può ripetersi più volte nella stessa partita. Conserva un solo gruppo alla volta. Il caso del Cavallo in cui le due carte producono lo stesso vincitore non si risolve tramite la sola nuova apertura. La prima variante, che posticipava il recupero esistente mentre restavano più ipotesi, è stata scartata dopo aver ridotto il replay critico da 20 a 8 prese conteggiate. La variante corrente lascia proseguire il recupero preesistente mentre le alternative sono aperte.

Il test delle zone passa attraverso la stessa verifica di origine, dimensioni e scala usata in produzione. Copre il ripiego sul rilevamento automatico dopo il cambio di monitor, il ripiego per zone sovrapposte e la successiva ricalibrazione. Usa scene simulate, senza aprire l'editor grafico.

Per ripetere la matrice usare i nove comandi del [test di riferimento](RECUPERO-BRISCOLA-SOTTO-TALLONE.md), con la PR #83 come riferimento e questa candidata come seconda esecuzione. Le partite sono sintetiche e la matrice ripete due distribuzioni con e senza calibrazione.

## Esito

| Misura | PR #83 | Candidata |
|---|---:|---:|
| Partite complete con storico esatto, senza interventi | 15/24 | 15/24 |
| Attribuzioni errate | 4 | 4 |
| Verifiche in ritardo | 263 | 263 |

Tutte le 15 partite già complete si chiudono ancora. La candidata resta sperimentale perché il completamento non migliora. Suite ordinaria con 139 test superati, zero fallimenti e 25 ignorati. Per distinguere alternative che danno lo stesso vincitore serve mantenere più ipotesi oltre la presa successiva e verificare le apparizioni successive della stessa carta.
