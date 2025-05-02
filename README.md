## Roadmap
1. Choosing validators
> 1. must be randomly chosen and should be unique, the previous row must seed the random function
> 2. use a vector for witness signatures
> 3. the account chain passed to Transaction::verify must be up to the time transaction was made
2. add account only after first transaction
> hold a self-transactions pool in memory, find witnesses and send signing request to each of them
> on response check the pool to find the target trx, and add the signature to it
> when verification passes for a trx, publish it
> On receiving nodes, if the sender had never been seen before, they should add it to the account_chain
3. Test and verify NAT traversal
4. Consensus of trxs
5. Fix TODO and FIXME comments
6. Add actual verification of data
7. Persist data
8. EVM
9. Swap pool support
