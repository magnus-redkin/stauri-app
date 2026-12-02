## ¿Qué es Web3 IM?

Un mensajero donde los mensajes viajan por una red entre pares en lugar del servidor de una empresa: nadie guarda todo el historial y nadie puede leerlo o borrarlo en el camino.

La cartera vive en la misma aplicación, porque la identidad detrás de los mensajes es la misma clave que guarda los fondos. No hay cuenta en un servidor: el par de claves es la cuenta.

[Documento completo](en/web3im.md)
[Status](https://status.im)

## ¿Qué es la red Status?

Status es un conjunto de programas de código abierto — la aplicación Status, el motor `status-go` y el transporte Waku — que juntos forman una sola red. Los nodos se encuentran entre sí mediante una lista de arranque e intercambian mensajes sellados; el mensajero y la cartera viajan por la misma red.

Stauri construye el mismo motor que Status — el `status-go` oficial — sin modificaciones. El motor lee la lista de perfiles una vez al empezar y la guarda en memoria; Stauri necesitaba leer la lista de otra red sin reiniciar la aplicación, así que añadió una función que cierra esa lista.

Ese cambio se envió upstream y fue aceptado en [status-im/status-go#8106](https://github.com/status-im/status-go/pull/8106): dos archivos, unas cuarenta líneas, sin criptografía ni claves — la lista que cierra guarda nombres de perfiles y ajustes, no secretos. El fork y el parche local ya no existen; Stauri compila `status-go` sin cambios.

Sin ello, cambiar de red pediría reiniciar la aplicación.

[Arquitectura](en/architecture.md)

## ¿Cómo obtengo un nombre ENS?

ENS es un nombre legible para una dirección: en lugar de una larga cadena de caracteres, la gente ve `yourname.eth` y puede pagarle.

En Stauri: abrir Perfil, elegir el nombre ENS, comprobar si está libre, mirar el precio y confirmar. El nombre se registra en el subdominio de Status (`yourname.stateofus.eth`) y pertenece a su dirección. Cuesta una tasa anual en ETH más la comisión de la red.

Un nombre no es un nombre de usuario: no ayuda a que nadie le encuentre en el mensajero, facilita que le paguen.

[ENS](https://ens.domains)

## ¿Cómo sincronizo dispositivos?

Sincronizar mueve un perfil — con sus claves e historial — de un dispositivo a otro. Ambos deben estar en la misma red local, por ejemplo el mismo Wi-Fi.

1. En el dispositivo que ya tiene el perfil, abra **Perfil** y pulse **«Código de sincronización»**. Stauri muestra un código numérico corto y espera: no cierre esa ventana.
2. En el segundo dispositivo, en la pantalla de entrada elija **«Restaurar o sincronizar»** y luego **«Sincronizar desde otro dispositivo»**.
3. Escriba el código del primer dispositivo.
4. Espere la confirmación: el perfil aparece en la lista y se entra con el mismo PIN o contraseña que en el dispositivo antiguo.

El código es de un solo uso y dura unos minutos: si caduca, pulse «Código de sincronización» otra vez. Si los dispositivos no se ven, compruebe que están en la misma subred y que el primero no está en una red Wi-Fi de invitados.

[Autenticación y sincronización](en/auth_and_sync.md)

## Descargar

La última versión está en la página de versiones. Allí están el AppImage para Linux, el APK para Android y el instalador para Windows.

![QR code](/docs/stauri_qr.png)

Apunta la cámara del teléfono al código y se abre la misma página.

[Descargar la última versión](https://github.com/magnus-redkin/stauri-app/releases/latest)

## Hecho y pendiente

Lo que funciona hoy y lo que viene. La lista es corta a propósito: solo lo que define el producto.

**HECHO**

- Perfil: crear, PIN, iniciar sesión, frase semilla, nombre para mostrar.
- Chats, canales, contactos, comentarios.
- Cartera: activos, enviar, recibir, intercambiar; nombre ENS.
- Market, fuentes externas, dApps en ventanas separadas.
- Cuatro temas, cuatro idiomas.
- Compilación para Android; cambio de red sin reiniciar.

**PENDIENTE**

- Compilación para Windows.
- Nombres `.eth` en Stauri: registrar, renovar y configurar registros sin un
  navegador dApp. Plan y etapas: [nombres `.eth`](en/ens_eth.md).
- Comprar cripto con dinero fiat (por ahora, marcador).
- `window.ethereum` en las ventanas de dApp.
- Historial de transacciones, NFT, puente.
- Keycard, notificaciones push.

[Planes y arquitectura](en/architecture.md)
