# BrisMaster 0.6.26

- Recupera le prese dimostrabili anche dopo una lacuna precedente e ricostruisce l’ultima presa quando le carte rimaste rendono la sequenza obbligata.
- Rileva le carte giocate affiancate anche quando il contorno è frammentato e la lettura usa un ritaglio automatico.
- Confronta la candidata con l’ultima release su 61 casi appaiati. La CI della PR #94 non ha rilevato regressioni. Nel replay mobile 91000 il punteggio finale è 45–75 e i checkpoint in ritardo scendono da 34 a 1.

La validazione comprende replay sintetici e una prova di cattura sul runner Windows. Rimane aperto il collaudo con una nuova partita reale annotata.
