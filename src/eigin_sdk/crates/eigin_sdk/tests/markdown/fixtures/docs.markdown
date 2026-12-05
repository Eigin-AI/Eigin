Site navigation: APIs: https://docs.example.com/en-US/docs/Web/API · About MDN-like docs: https://docs.example.com/en-US/about · Learn web development: https://docs.example.com/en-US/docs/Learn · Web reference: https://docs.example.com/en-US/docs/Web

# fetch()

The `fetch()` method starts an HTTP request and returns a promise. Unlike `XMLHttpRequest`, it works with promises.

Calling [`fetch(resource, options)`](https://docs.example.com/en-US/docs/Web/API/fetch#usage) returns a `Promise` that resolves to a `Response` object once headers arrive.

## Requesting JSON

A minimal request looks like this:

```javascript
async function getData() {
  const response = await fetch("https://api.example.org/products.json");
  if (!response.ok) {
    throw new Error(`Status: ${response.status}`);
  }
  return response.json();
}
```

## Request options

| Option | Default | Description |
| --- | --- | --- |
| `method` | GET | The request method |
| `mode` | cors | Cross-origin behavior |
| `credentials` | same-origin | Cookie policy for the request |

## See also

- [Headers](https://docs.example.com/en-US/docs/Web/API/Headers)
    - [append()](https://docs.example.com/en-US/docs/Web/API/Headers/append)
    - [get()](https://docs.example.com/en-US/docs/Web/API/Headers/get)
- [Request](https://docs.example.com/en-US/docs/Web/API/Request)