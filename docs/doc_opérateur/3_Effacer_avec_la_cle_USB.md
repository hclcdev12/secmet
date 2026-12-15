# 3. Effacer avec la clé USB

La clé SecMet démarre l'appareil à effacer (portable, PC) sans rien installer dessus.

## Démarrer sur la clé

1. Appareil **éteint**, branchez la clé SecMet.
2. Allumez-le en appuyant aussitôt sur la touche du **menu de démarrage** : **F12**, **F9**, **Échap** ou **F2** selon la marque.
3. Choisissez la **clé USB** dans le menu.
4. SecMet s'ouvre tout seul. Mot de passe : **`secmet`**.

## Cas A : un seul appareil

1. Au démarrage, SecMet propose un lot : choisissez **Sans lot**.
2. **Cochez** le ou les disques de l'appareil. La clé SecMet est grisée (« disque système ») : elle ne peut pas être cochée.
3. **Lancer la suppression sécurisée**, relisez le récapitulatif, puis **Oui**.
4. Attendez la fin (états : voir le tableau ci-dessous).
5. Cliquez **Générer le PDF**, entrez votre nom, validez. Le certificat est copié sur la clé.
6. Éteignez l'appareil (menu → *Éteindre*), puis retirez la clé.

## Cas B : un lot de plusieurs appareils

Un lot regroupe tous les appareils d'une même mission. À la fin, vous obtenez **un seul certificat groupé**.

**Premier appareil**

1. Au démarrage, choisissez **Ouvrir un lot**. Entrez votre nom et, si vous l'avez, la **référence client**. Cliquez **Ouvrir**.
2. Cochez les disques, **Lancer la suppression sécurisée**, puis **Oui**.
3. À la fin, le message **« Machine enregistrée au lot »** s'affiche. Les certificats sont faits automatiquement : **pas besoin de « Générer le PDF »**.
4. Éteignez l'appareil, retirez la clé.

**Appareils suivants**

1. Démarrez l'appareil suivant sur la clé.
2. SecMet propose de continuer le lot ouvert : **Continuer**.
3. Effacez comme pour le premier, puis éteignez.

**Fin de la mission**

1. Sur le dernier appareil, une fois l'effacement fini, cliquez **Clôturer** dans le bandeau du lot.
2. Le certificat groupé est créé et copié sur la clé. Plus aucun appareil ne peut être ajouté à ce lot.

Pour récupérer les certificats, voir la fiche 4.

## Préparer un regroupement (mission sur plusieurs clés)

Si plusieurs opérateurs traitent la même mission, chacun avec sa clé, les lots seront ensuite réunis avec **SecMet Regroupement**. Pour que ça se passe bien :

1. **Même référence client sur chaque clé.** À l'ouverture du lot, tapez exactement la même référence, à la lettre près (par exemple `CMD-2026-0142`). Le nom du lot (`L-…`) est donné automatiquement : c'est la référence client qui relie les lots entre eux.
2. **Un lot par clé pour la mission.** Ne mélangez pas deux missions dans le même lot.
3. **Clôturez le lot de chaque clé** à la fin de la mission. Un lot non clôturé est refusé au regroupement.
4. **Ne touchez à rien dans le dossier du lot** sur SECMET-EXP : ne renommez rien, ne supprimez rien, n'ajoutez rien. Copiez le dossier entier.

Pour la suite, voir la fiche 5, [Regrouper les lots de plusieurs clés](5_Regrouper_plusieurs_cles.md).

## États d'un disque en fin d'effacement

| État | Signification | Que faire |
|---|---|---|
| **TERMINÉ** | Effacé et vérifié | Rien |
| **ÉCHEC** | Pas effacé, mais récupérable | Lisez la consigne, puis **Relancer les échoués** |
| **À DÉTRUIRE** | Aucun effacement logiciel possible | Mettez le disque de côté pour la destruction physique. Il figure sur le bordereau de destruction du lot. |

## En cas de problème

| Problème | Que faire |
|---|---|
| L'appareil ne démarre pas sur la clé | Activez le démarrage USB dans le BIOS. Sinon, démontez le disque et effacez-le sur un poste (fiche 2). |
| « Secure Boot violation » | Dans le BIOS, activez « Allow Microsoft 3rd party UEFI CA ». |
| Écran noir plus d'une minute | Redémarrez en maintenant **Échap**, puis choisissez *mode sans échec graphique*. |
| Disque **GELÉ** | Cliquez **Dégeler**, puis **Mettre en veille**. Réveillez l'appareil avec le bouton d'alimentation, puis cliquez **Rafraîchir**. |
| Coupure de courant pendant un effacement | Redémarrez sur la clé, **Continuer** le lot, puis relancez l'appareil interrompu. |
| SecMet signale une **horloge** fausse | Cliquez **Garder l'horloge du poste**. Le certificat le signalera. |

Ne débranchez jamais la clé pendant qu'un appareil tourne dessus.
