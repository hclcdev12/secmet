# 1. Créer une clé USB SecMet

## Il vous faut

- Une clé USB de **16 Go ou plus** (USB 3 conseillé). **Tout son contenu sera effacé.**
- Le programme **SecMet Clé USB**, sur la page de téléchargement de SecMet :
  - Windows : `secmet-key-writer_<version>_x86_64.exe`
  - Linux : `secmet-key-writer_<version>_x86_64.AppImage`

## Étapes

1. **Lancez SecMet Clé USB.**
   - Windows : si « Windows a protégé votre ordinateur » s'affiche, cliquez *Informations complémentaires* puis *Exécuter quand même*. Acceptez la demande d'administrateur.
   - Linux : clic droit sur le fichier → *Propriétés* → cochez *Autoriser l'exécution*, puis double-clic.
2. **Image** : cliquez **Télécharger**. L'image est vérifiée automatiquement.
3. **Clé USB** : choisissez votre clé dans la liste, puis **Continuer**.
4. **Confirmation** : cochez « J'ai vérifié qu'il s'agit de la bonne clé », puis **Effacer et écrire la clé**.
5. **Attendez** la fin (10 à 25 minutes). **Ne débranchez pas la clé.**
6. Quand **Clé prête** s'affiche : éjectez la clé, puis débranchez-la.

La clé est prête. Au premier démarrage sur un PC, elle se prépare toute seule en quelques secondes.

## Bon à savoir

- Le mot de passe de la clé est **`secmet`**. Il est demandé au lancement de SecMet.
- Sous Windows, la clé n'apparaît que sous un seul lecteur : **SECMET-EXP**. C'est là qu'arrivent les certificats.
- Si Windows propose de **formater** un lecteur de la clé : **Annuler**.

## En cas de problème

| Problème | Que faire |
|---|---|
| La clé n'apparaît pas dans la liste | Elle doit faire au moins 12 Go. Débranchez-la, rebranchez-la. |
| « Clé non écrite » | Cliquez **Réessayer sur la même clé**. Si ça échoue encore, prenez une autre clé. |
| « Volume utilisé par un autre programme » (Windows) | Fermez les fenêtres de l'Explorateur ouvertes sur la clé, puis réessayez. |
